//! Built-in patterns and PCRE2 compilation.
//!
//! Patterns are PCRE2 (users rely on things like `\K` and lookarounds), compiled
//! the same way the original compiled them: UTF + UCP, duplicate group names
//! allowed so several patterns can each define a `(?<match>...)` group.

use pcre2::bytes::{Regex, RegexBuilder};

pub const BUILTIN_PATTERNS: &[(&str, &str)] = &[
    ("ip", r"\d{1,3}\.\d{1,3}\.\d{1,3}\.\d{1,3}"),
    (
        "uuid",
        "[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}",
    ),
    ("sha", "[0-9a-f]{7,128}"),
    ("digit", "[0-9]{4,}"),
    (
        "url",
        r#"((https?://|git@|git://|ssh://|ftp://|file:///)[^\s()"']+)"#,
    ),
    ("path", r"(([.\w\-~\$@]+)?(/[.\w\-@]+)+/?)"),
    ("hex", "(0x[0-9a-fA-F]+)"),
    (
        "kubernetes",
        "(deployment.app|binding|componentstatuse|configmap|endpoint|event|limitrange|namespace|node|persistentvolumeclaim|persistentvolume|pod|podtemplate|replicationcontroller|resourcequota|secret|serviceaccount|service|mutatingwebhookconfiguration.admissionregistration.k8s.io|validatingwebhookconfiguration.admissionregistration.k8s.io|customresourcedefinition.apiextension.k8s.io|apiservice.apiregistration.k8s.io|controllerrevision.apps|daemonset.apps|deployment.apps|replicaset.apps|statefulset.apps|tokenreview.authentication.k8s.io|localsubjectaccessreview.authorization.k8s.io|selfsubjectaccessreviews.authorization.k8s.io|selfsubjectrulesreview.authorization.k8s.io|subjectaccessreview.authorization.k8s.io|horizontalpodautoscaler.autoscaling|cronjob.batch|job.batch|certificatesigningrequest.certificates.k8s.io|events.events.k8s.io|daemonset.extensions|deployment.extensions|ingress.extensions|networkpolicies.extensions|podsecuritypolicies.extensions|replicaset.extensions|networkpolicie.networking.k8s.io|poddisruptionbudget.policy|clusterrolebinding.rbac.authorization.k8s.io|clusterrole.rbac.authorization.k8s.io|rolebinding.rbac.authorization.k8s.io|role.rbac.authorization.k8s.io|storageclasse.storage.k8s.io)[[:alnum:]_#$%&+=/@-]+",
    ),
    // Deployment-managed pod names like "nginx-deployment-66b6c48dd5-7xb2r".
    // Kubernetes hashes use a restricted alphabet (no vowels, no 0/1/3), see
    // https://github.com/kubernetes/apimachinery/blob/master/pkg/util/rand/rand.go
    (
        "kubernetes-pod",
        "[a-z][a-z0-9-]*[a-z0-9]-[bcdfghjklmnpqrstvwxz2456789]{5,10}-[bcdfghjklmnpqrstvwxz2456789]{5}",
    ),
    (
        "git-status",
        "(modified|deleted|deleted by us|new file): +(?<match>.+)",
    ),
    (
        "git-status-branch",
        "Your branch is up to date with '(?<match>.*)'.",
    ),
    ("diff", r"(---|\+\+\+) [ab]/(?<match>.*)"),
];

pub fn builtin(name: &str) -> Option<&'static str> {
    BUILTIN_PATTERNS
        .iter()
        .find(|(n, _)| *n == name)
        .map(|(_, p)| *p)
}

/// Inline option enabling duplicate group names (the crate has no builder flag).
const DUPNAMES: &str = "(?J)";

pub fn compile(pattern: &str) -> Result<Regex, pcre2::Error> {
    RegexBuilder::new()
        .utf(true)
        .ucp(true)
        .jit_if_available(true)
        .build(&format!("{DUPNAMES}{pattern}"))
}

/// Checks a user pattern, with error offsets relative to what the user wrote.
pub fn validate(pattern: &str) -> Result<(), String> {
    compile(pattern).map(drop).map_err(|e| {
        // Display is "PCRE2: error compiling pattern at offset N: message".
        let text = e.to_string();
        let message = text.splitn(3, ": ").nth(2).unwrap_or(&text);
        match e.offset() {
            Some(offset) => format!(
                "invalid pattern at offset {}: {message}",
                offset.saturating_sub(DUPNAMES.len())
            ),
            None => format!("invalid pattern: {message}"),
        }
    })
}

/// Pattern matching `text` literally.
pub fn escape(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len());
    for c in text.chars() {
        // A backslash before ASCII punctuation always means the character itself.
        if c.is_ascii_punctuation() {
            escaped.push('\\');
        }
        escaped.push(c);
    }
    escaped
}

/// Compiles every pattern into a single alternation, earlier patterns win.
pub fn compile_all<S: AsRef<str>>(patterns: &[S]) -> Result<Regex, pcre2::Error> {
    let joined: Vec<&str> = patterns.iter().map(AsRef::as_ref).collect();
    compile(&format!("({})", joined.join("|")))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Captured text of every match: the first participating `match` group, or
    /// the whole match.
    fn matches_for(pattern_name: &str, input: &str) -> Vec<String> {
        let re = compile(builtin(pattern_name).unwrap()).unwrap();
        let match_groups: Vec<usize> = re
            .capture_names()
            .iter()
            .enumerate()
            .filter(|(_, n)| n.as_deref() == Some("match"))
            .map(|(i, _)| i)
            .collect();
        re.captures_iter(input.as_bytes())
            .map(|caps| {
                let caps = caps.unwrap();
                let m = match_groups
                    .iter()
                    .find_map(|&i| caps.get(i))
                    .or(caps.get(0))
                    .unwrap();
                String::from_utf8(m.as_bytes().to_vec()).unwrap()
            })
            .collect()
    }

    #[test]
    fn escape_matches_literally() {
        let text = r#"a.b*c(d)[e]{f}|g^h$i+j?k\l/m'n"o#p õ🍺"#;
        let re = compile(&escape(text)).unwrap();
        let haystack = format!("x{text}x");
        let m = re.find(haystack.as_bytes()).unwrap().unwrap();
        assert_eq!(m.as_bytes(), text.as_bytes());
        assert!(!compile(&escape(".")).unwrap().is_match(b"x").unwrap());
    }

    #[test]
    fn ip() {
        let input = "foo\n  192.168.0.1\n  127.0.0.1\n  foofofo\n";
        assert_eq!(matches_for("ip", input), ["192.168.0.1", "127.0.0.1"]);
    }

    #[test]
    fn uuid() {
        let input = "foo
      d6f4b4ac-4b78-4d79-96a1-eb9ab72f2c59
      7a8e24d1-5a81-4f5a-bc6a-9d7f9818a8c4
      bar";
        assert_eq!(
            matches_for("uuid", input),
            [
                "d6f4b4ac-4b78-4d79-96a1-eb9ab72f2c59",
                "7a8e24d1-5a81-4f5a-bc6a-9d7f9818a8c4"
            ]
        );
    }

    #[test]
    fn sha() {
        let input = "foo\n fc4fea27210bc0d85b74f40866e12890e3788134\n fc4fea2\n bar";
        assert_eq!(
            matches_for("sha", input),
            ["fc4fea27210bc0d85b74f40866e12890e3788134", "fc4fea2"]
        );
    }

    #[test]
    fn digit() {
        assert_eq!(
            matches_for("digit", "foo\n 12345\n 67891011\n bar"),
            ["12345", "67891011"]
        );
    }

    #[test]
    fn url() {
        assert_eq!(
            matches_for("url", "foo\n https://geocities.com\n bar"),
            ["https://geocities.com"]
        );
    }

    #[test]
    fn path() {
        let input = "absolute paths /foo/bar/lol\n relative paths ./foo/bar/lol\n home paths ~/foo/bar/lol\n bar";
        assert_eq!(
            matches_for("path", input),
            ["/foo/bar/lol", "./foo/bar/lol", "~/foo/bar/lol"]
        );
    }

    #[test]
    fn hex() {
        let input = "hello 0xcafe\n 0xcaca\n 0xdeadbeef hehehe 0xCACA";
        assert_eq!(
            matches_for("hex", input),
            ["0xcafe", "0xcaca", "0xdeadbeef", "0xCACA"]
        );
    }

    #[test]
    fn kubernetes() {
        let input = "deployment.apps/zookeeper created\npod/nginx-deployment-66b6c48dd5-7xb2r";
        assert_eq!(
            matches_for("kubernetes", input),
            [
                "deployment.apps/zookeeper",
                "pod/nginx-deployment-66b6c48dd5-7xb2r"
            ]
        );
        assert_eq!(
            matches_for("kubernetes-pod", input),
            ["nginx-deployment-66b6c48dd5-7xb2r"]
        );
    }

    const GIT_STATUS: &str = "
Your branch is up to date with 'origin/crystal-rewrite'.

Changes to be committed:
  (use \"git restore --staged <file>...\" to unstage)
        deleted:    CHANGELOG.md
        new file:   wat

Changes not staged for commit:
  (use \"git add <file>...\" to update what will be committed)
        modified:   Makefile
        modified:   src/fingers/config.cr
";

    #[test]
    fn git_status() {
        assert_eq!(
            matches_for("git-status", GIT_STATUS),
            ["CHANGELOG.md", "wat", "Makefile", "src/fingers/config.cr"]
        );
    }

    #[test]
    fn git_status_branch() {
        assert_eq!(
            matches_for("git-status-branch", GIT_STATUS),
            ["origin/crystal-rewrite"]
        );
    }

    #[test]
    fn diff() {
        let input = "  diff --git a/spec/x.cr b/spec/x.cr
  index 5281097..6c9c18e 100644
  --- a/spec/x.cr
  +++ b/spec/x.cr";
        assert_eq!(matches_for("diff", input), ["spec/x.cr", "spec/x.cr"]);
    }

    #[test]
    fn combined_patterns_allow_duplicate_match_groups() {
        let all: Vec<&str> = BUILTIN_PATTERNS.iter().map(|(_, p)| *p).collect();
        let re = compile_all(&all).unwrap();
        let n = re
            .capture_names()
            .iter()
            .filter(|n| n.as_deref() == Some("match"))
            .count();
        assert_eq!(n, 3);
    }

    #[test]
    fn supports_pcre_only_syntax() {
        // \K and lookbehind are used in real configs, e.g. '(?:^|\b):\s*\K.+'
        let re = compile(r"(?:^|\b):\s*\K.+").unwrap();
        let m = re.find(b"password: hunter2").unwrap().unwrap();
        assert_eq!(m.as_bytes(), b"hunter2");
        assert!(compile(r"(?<=foo)bar").is_ok());
    }

    #[test]
    fn rejects_invalid_patterns_with_user_relative_offsets() {
        assert_eq!(
            validate("ab(cd"),
            Err("invalid pattern at offset 5: missing closing parenthesis".into())
        );
        assert!(validate("(?<match>a)|(?<match>b)").is_ok());
    }
}
