use crate::constants::DEFAULT_TERM_WIDTH;
use crate::types::ApplyOutputOpts;
use owo_colors::OwoColorize;

pub fn dump_config(code: &str, description: Option<&str>, opts: &ApplyOutputOpts) -> String {
    let mut ret = String::new();

    if let Some(description) = description {
        ret.push_str(&banner("BEGIN", description));
    }

    if opts.line_no {
        code.lines()
            .enumerate()
            .for_each(|(i, l)| ret.push_str(&format!("{:>5} | {}\n", i + 1, l)));
    } else {
        code.lines().for_each(|l| ret.push_str(&format!("{l}\n")));
    }

    if let Some(description) = description {
        ret.push_str(&banner("END", description));
    }
    ret
}

pub fn dump_diff(
    existing: &str,
    desired: &str,
    description: Option<&str>,
    opts: &ApplyOutputOpts,
) -> String {
    let mut ret = String::new();

    if let Some(description) = description {
        ret.push_str(&banner("BEGIN", &format!("{description} diff")));
    }

    for diff in diff::lines(existing, desired) {
        match diff {
            diff::Result::Left(l) if opts.colour => ret.push_str(&format!("-{}\n", l.red())),
            diff::Result::Left(l) => ret.push_str(&format!("-{l}\n")),
            diff::Result::Both(_, _) => (),
            diff::Result::Right(r) if opts.colour => ret.push_str(&format!("+{}\n", r.green())),
            diff::Result::Right(r) => ret.push_str(&format!("+{r}\n")),
        }
    }

    if let Some(description) = description {
        ret.push_str(&banner("END", &format!("{description} diff")));
    }
    ret
}

fn banner(marker: &str, description: &str) -> String {
    let mut ret = format!("--- {marker} {description} ");
    ret.push_str("-".repeat(DEFAULT_TERM_WIDTH - ret.len()).as_str());
    ret.push('\n');
    ret
}

#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn test_dump_config() {
        let code = indoc::indoc! { r#"
            (directory/ensure "/example/dir_4"
                  :create-from "http://example.com/files/archive.tar"
                  (file/checksum
                    :algorithm "sha512"
                    :suffix "sha512"))
            "#
        };

        assert_eq!(
            indoc::indoc! { r#"
            --- BEGIN Test Code ------------------------------------------------------------
                1 | (directory/ensure "/example/dir_4"
                2 |       :create-from "http://example.com/files/archive.tar"
                3 |       (file/checksum
                4 |         :algorithm "sha512"
                5 |         :suffix "sha512"))
            --- END Test Code --------------------------------------------------------------
            "#
            },
            dump_config(
                code,
                Some("Test Code"),
                &ApplyOutputOpts {
                    colour: false,
                    line_no: true,
                    dump_configs: false,
                    dump_diffs: false,
                }
            )
        );

        assert_eq!(
            indoc::indoc! { r#"
            (directory/ensure "/example/dir_4"
                  :create-from "http://example.com/files/archive.tar"
                  (file/checksum
                    :algorithm "sha512"
                    :suffix "sha512"))
            "#
            },
            dump_config(
                code,
                None,
                &ApplyOutputOpts {
                    colour: false,
                    line_no: false,
                    dump_configs: false,
                    dump_diffs: false,
                }
            )
        );
    }

    #[test]
    fn test_dump_diff() {
        let existing = indoc::indoc! { r#"
            Gurp is a config management tool.
            Gurp is written in Rust.
            Gurp runs on illumos.
            Gurp does not use YAML.
            "#
        };

        let desired = indoc::indoc! { r#"
            Gurp is a config management tool.
            Gurp is written in Janet.
            Gurp runs on illumos.
            Gurp definitely does not use YAML and never will.
            "#
        };

        assert_eq!(
            indoc::indoc! { r#"
                --- BEGIN Testing diff ---------------------------------------------------------
                -Gurp is written in Rust.
                +Gurp is written in Janet.
                -Gurp does not use YAML.
                +Gurp definitely does not use YAML and never will.
                --- END Testing diff -----------------------------------------------------------
            "#
            },
            dump_diff(
                existing,
                desired,
                Some("Testing"),
                &ApplyOutputOpts {
                    colour: false,
                    line_no: true,
                    dump_configs: false,
                    dump_diffs: true,
                }
            )
        );

        assert_eq!(
            indoc::indoc! { "
                 --- BEGIN Testing diff ---------------------------------------------------------
                 -\u{1b}[31mGurp is written in Rust.\u{1b}[39m
                 +\u{1b}[32mGurp is written in Janet.\u{1b}[39m
                 -\u{1b}[31mGurp does not use YAML.\u{1b}[39m
                 +\u{1b}[32mGurp definitely does not use YAML and never will.\u{1b}[39m
                 --- END Testing diff -----------------------------------------------------------
            "
            },
            dump_diff(
                existing,
                desired,
                Some("Testing"),
                &ApplyOutputOpts {
                    colour: true,
                    line_no: true,
                    dump_configs: false,
                    dump_diffs: true,
                }
            )
        );
    }
}
