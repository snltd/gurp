use std::fmt::Display;

#[derive(Default)]
pub struct Drift {
    descs: Vec<String>,
    args: Vec<String>,
}

impl Drift {
    /// Record a difference between current and wanted, if there is one
    pub fn check<T: PartialEq + Display>(&mut self, name: &str, flag: &str, current: &T, want: &T) {
        if current != want {
            self.descs.push(format!("{name}: {current} -> {want}"));
            self.args.push(flag.to_owned());
            self.args.push(want.to_string());
        }
    }

    pub fn check_opt<T: PartialEq + Display>(
        &mut self,
        name: &str,
        flag: &str,
        current: &Option<T>,
        want: &Option<T>,
    ) {
        if let Some(w) = want
            && current.as_ref() != Some(w)
        {
            let cur = current
                .as_ref()
                .map_or("unset".to_owned(), ToString::to_string);
            self.descs.push(format!("{name}: {cur} -> {w}"));
            self.args.push(flag.to_owned());
            self.args.push(w.to_string());
        }
    }

    pub fn is_empty(&self) -> bool {
        self.descs.is_empty()
    }

    pub fn summary(&self) -> String {
        self.descs.join(", ")
    }

    pub fn args(&self) -> &[String] {
        &self.args
    }
}
