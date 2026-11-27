//! Hint generation using an n-ary Huffman tree over the keyboard alphabet.
//!
//! The output order matches the original implementation exactly: hints are
//! sorted by length (stable), and the hinter pops them from the end.

use std::collections::{BTreeMap, VecDeque};

struct Node {
    weight: i64,
    children: Vec<Node>,
}

/// Max-priority queue, FIFO among items with equal priority.
#[derive(Default)]
struct PriorityQueue {
    buckets: BTreeMap<i64, VecDeque<Node>>,
    len: usize,
}

impl PriorityQueue {
    fn push(&mut self, node: Node) {
        self.buckets.entry(node.weight).or_default().push_back(node);
        self.len += 1;
    }

    fn pop(&mut self) -> Option<Node> {
        let mut entry = self.buckets.last_entry()?;
        let node = entry.get_mut().pop_front();
        if entry.get().is_empty() {
            entry.remove();
        }
        self.len -= 1;
        node
    }
}

pub fn generate_hints(alphabet: &[String], n: usize) -> Vec<String> {
    if n <= alphabet.len() {
        return alphabet.to_vec();
    }

    let arity = alphabet.len();
    let mut queue = PriorityQueue::default();
    for i in 0..n {
        queue.push(Node {
            weight: -(i as i64),
            children: Vec::new(),
        });
    }

    let mut n_branches = initial_number_of_branches(n, arity);
    while queue.len > 1 {
        let children: Vec<Node> = (0..n_branches.min(queue.len))
            .filter_map(|_| queue.pop())
            .collect();
        let weight = children.iter().map(|c| c.weight).sum();
        queue.push(Node { weight, children });
        n_branches = arity;
    }

    let mut result = Vec::with_capacity(n);
    if let Some(root) = queue.pop() {
        collect_leaves(&root, &mut String::new(), alphabet, &mut result);
    }
    result.sort_by_key(|hint| hint.chars().count());
    result
}

fn initial_number_of_branches(n: usize, arity: usize) -> usize {
    let (n, arity) = (n as i64, arity as i64);
    let mut result = 1;
    for t in 1..=(n / arity + 1) {
        result = n - t * (arity - 1);
        if (2..=arity).contains(&result) {
            break;
        }
        result = arity;
    }
    result as usize
}

fn collect_leaves(node: &Node, path: &mut String, alphabet: &[String], out: &mut Vec<String>) {
    if node.children.is_empty() {
        out.push(path.clone());
        return;
    }
    for (index, child) in node.children.iter().enumerate() {
        let len = path.len();
        path.push_str(&alphabet[index]);
        collect_leaves(child, path, alphabet, out);
        path.truncate(len);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn alphabet(s: &str) -> Vec<String> {
        s.chars().map(String::from).collect()
    }

    #[test]
    fn returns_alphabet_when_it_has_enough_letters() {
        assert_eq!(generate_hints(&alphabet("asdf"), 3), alphabet("asdf"));
    }

    #[test]
    fn works_for_5() {
        assert_eq!(
            generate_hints(&alphabet("asdf"), 5),
            ["s", "d", "f", "aa", "as"]
        );
    }

    #[test]
    fn works_for_50() {
        let expected = [
            "aaa", "aas", "aad", "aaf", "asa", "ass", "asd", "asf", "ada", "ads", "add", "adf",
            "afa", "afd", "aff", "saa", "sas", "sad", "saf", "ssa", "sss", "ssd", "ssf", "sda",
            "sds", "sdd", "sdf", "sfa", "afsa", "afss", "afsd", "afsf", "sfsa", "sfss", "sfsd",
            "sfsf", "sfda", "sfds", "sfdd", "sfdf", "sffa", "sffs", "sffd", "sfffa", "sfffs",
            "sfffd", "sffffa", "sffffs", "sffffd", "sfffff",
        ];
        assert_eq!(generate_hints(&alphabet("asdf"), 50), expected);
    }

    #[test]
    fn generates_unique_prefix_free_hints_for_large_inputs() {
        let alpha = alphabet("asdfwerzxvjklmuopghtyb");
        let hints = generate_hints(&alpha, 5000);
        assert_eq!(hints.len(), 5000);
        let mut sorted = hints.clone();
        sorted.sort();
        // In lexicographic order a prefix sorts right before its extensions.
        for pair in sorted.windows(2) {
            assert!(
                !pair[1].starts_with(pair[0].as_str()),
                "{} prefixes {}",
                pair[0],
                pair[1]
            );
        }
    }
}
