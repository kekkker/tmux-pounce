#[derive(Debug, Default)]
pub struct State {
    pub multi_mode: bool,
    /// Hint letters typed so far.
    pub input: String,
    /// `main`, `shift`, `ctrl` or `alt`.
    pub modifier: String,
    pub selected_hints: Vec<String>,
    pub multi_matches: Vec<String>,
    pub result: String,
    pub exiting: bool,
}
