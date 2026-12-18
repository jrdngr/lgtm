//! Picking flags and words out of a command's arguments.

/// Arguments left to parse.
pub struct Flags {
    pub args: Vec<String>,
}

impl Flags {
    pub fn new(args: &[String]) -> Self {
        Flags {
            args: args.to_vec(),
        }
    }

    pub fn switch(&mut self, name: &str) -> bool {
        let before = self.args.len();
        self.args.retain(|a| a != name);
        self.args.len() != before
    }

    pub fn value(&mut self, name: &str) -> Result<Option<String>, String> {
        let Some(i) = self.args.iter().position(|a| a == name) else {
            return Ok(None);
        };
        if i + 1 >= self.args.len() {
            return Err(format!("{name} needs a value"));
        }
        let v = self.args.remove(i + 1);
        self.args.remove(i);
        Ok(Some(v))
    }

    pub fn positional(&mut self, what: &str) -> Result<String, String> {
        let i = self
            .args
            .iter()
            .position(|a| !a.starts_with("--"))
            .ok_or(format!("missing {what}"))?;
        Ok(self.args.remove(i))
    }

    /// Everything left, then everything after `--`, as one string.
    pub fn text(&mut self, what: &str, rest: &[String]) -> Result<String, String> {
        let mut words = std::mem::take(&mut self.args);
        words.extend_from_slice(rest);
        if words.is_empty() {
            return Err(format!("missing {what}"));
        }
        Ok(words.join(" "))
    }

    pub fn done(&self) -> Result<(), String> {
        match self.args.first() {
            Some(a) => Err(format!("unexpected argument: {a}")),
            None => Ok(()),
        }
    }
}
