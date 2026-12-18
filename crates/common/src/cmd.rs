use std::process::Command;

pub fn to_string(cmd: &Command) -> String {
    let program = cmd.get_program().to_string_lossy();
    let args = cmd
        .get_args()
        .map(|a| a.to_string_lossy())
        .collect::<Vec<_>>()
        .join(" ");

    format!("{program} {args}")
}

#[cfg(test)]
mod test {
    use super::*;
    use crate::constants::PS_BIN;

    #[test]
    fn test_to_string() {
        let mut cmd = Command::new(PS_BIN);
        cmd.arg("-ef");
        assert_eq!("/bin/ps -ef".to_owned(), to_string(&cmd));
    }
}
