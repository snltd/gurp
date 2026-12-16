use anyhow::Context;
use url::Url;

pub trait Filename {
    fn filename(&self) -> anyhow::Result<String>;
}

impl Filename for Url {
    fn filename(&self) -> anyhow::Result<String> {
        let mut seggies = self
            .path_segments()
            .with_context(|| format!("cannot get path segments of {}", self.as_str()))?;

        Ok(seggies
            .next_back()
            .with_context(|| format!("cannot get filename of {}", self.as_str()))?
            .to_string())
    }
}

pub trait WithSuffix {
    fn with_suffix(&self, suffix: &str) -> anyhow::Result<Url>;
}

impl WithSuffix for Url {
    fn with_suffix(&self, suffix: &str) -> anyhow::Result<Url> {
        let basename = self.filename()?;
        // The "./" stops a colon in the basename being parsed as a URL scheme.
        Ok(self.join(&format!("./{basename}.{suffix}"))?)
    }
}

// mostly LLM-generated tests
#[cfg(test)]
mod test {
    use super::*;

    fn url(s: &str) -> Url {
        Url::parse(s).unwrap()
    }

    // --- Filename ---

    #[test]
    fn filename_simple() {
        assert_eq!(
            url("http://example.com/a/b.txt").filename().unwrap(),
            "b.txt"
        );
    }

    #[test]
    fn filename_multiple_dots() {
        assert_eq!(
            url("https://example.com/dl/foo.tar.gz").filename().unwrap(),
            "foo.tar.gz"
        );
    }

    #[test]
    fn filename_file_url() {
        assert_eq!(url("file:///tmp/foo.bin").filename().unwrap(), "foo.bin");
    }

    #[test]
    fn filename_ignores_query_and_fragment() {
        assert_eq!(
            url("http://example.com/a/b.txt?x=1&y=2#frag")
                .filename()
                .unwrap(),
            "b.txt"
        );
    }

    #[test]
    fn filename_stays_percent_encoded() {
        // path_segments() returns the raw (still encoded) segment.
        assert_eq!(
            url("http://example.com/a/my%20file.txt")
                .filename()
                .unwrap(),
            "my%20file.txt"
        );
    }

    #[test]
    fn filename_trailing_slash_is_empty() {
        // The final segment after a trailing slash is the empty string.
        assert_eq!(url("http://example.com/a/b/").filename().unwrap(), "");
    }

    #[test]
    fn filename_of_bare_host_is_empty() {
        // "http://example.com" normalises to path "/", i.e. one empty segment.
        assert_eq!(url("http://example.com").filename().unwrap(), "");
    }

    #[test]
    fn filename_dot_segments_are_normalised_by_url() {
        assert_eq!(
            url("http://example.com/a/b/../c.txt").filename().unwrap(),
            "c.txt"
        );
    }

    #[test]
    fn filename_cannot_be_a_base_errors_with_context() {
        let err = url("mailto:someone@example.com").filename().unwrap_err();
        assert_eq!(
            err.to_string(),
            "cannot get path segments of mailto:someone@example.com"
        );
    }

    #[test]
    fn filename_data_url_errors() {
        assert!(url("data:text/plain,hello").filename().is_err());
    }

    // --- WithSuffix ---

    #[test]
    fn with_suffix_simple() {
        let u = url("http://example.com/a/b.txt")
            .with_suffix("sig")
            .unwrap();
        assert_eq!(u.as_str(), "http://example.com/a/b.txt.sig");
    }

    #[test]
    fn with_suffix_keeps_host_scheme_and_directory() {
        let u = url("https://user@example.com:8443/x/y/z.tar.gz")
            .with_suffix("sha256")
            .unwrap();
        assert_eq!(
            u.as_str(),
            "https://user@example.com:8443/x/y/z.tar.gz.sha256"
        );
    }

    #[test]
    fn with_suffix_file_url() {
        let u = url("file:///tmp/foo.tar.gz").with_suffix("sha256").unwrap();
        assert_eq!(u.as_str(), "file:///tmp/foo.tar.gz.sha256");
    }

    #[test]
    fn with_suffix_drops_query_and_fragment() {
        // join() with a relative reference replaces the query and fragment.
        let u = url("http://example.com/a/b.txt?token=abc#frag")
            .with_suffix("sig")
            .unwrap();
        assert_eq!(u.as_str(), "http://example.com/a/b.txt.sig");
    }

    #[test]
    fn with_suffix_preserves_percent_encoding() {
        let u = url("http://example.com/a/my%20file.txt")
            .with_suffix("sig")
            .unwrap();
        assert_eq!(u.as_str(), "http://example.com/a/my%20file.txt.sig");
    }

    #[test]
    fn with_suffix_trailing_slash_yields_dotfile() {
        // Empty basename, so the result is just ".sig" in that directory.
        let u = url("http://example.com/a/").with_suffix("sig").unwrap();
        assert_eq!(u.as_str(), "http://example.com/a/.sig");
    }

    #[test]
    fn with_suffix_bare_host() {
        let u = url("http://example.com").with_suffix("sig").unwrap();
        assert_eq!(u.as_str(), "http://example.com/.sig");
    }

    #[test]
    fn with_suffix_propagates_filename_error() {
        let err = url("mailto:someone@example.com")
            .with_suffix("sig")
            .unwrap_err();
        assert_eq!(
            err.to_string(),
            "cannot get path segments of mailto:someone@example.com"
        );
    }

    #[test]
    fn with_suffix_filename_containing_colon() {
        let u = url("http://example.com/a/foo:bar")
            .with_suffix("sig")
            .unwrap();
        assert_eq!(u.as_str(), "http://example.com/a/foo:bar.sig");
    }

    #[test]
    fn with_suffix_filename_that_looks_like_a_scheme() {
        // Without the "./" prefix this would be parsed as an absolute "https:" URL.
        let u = url("http://example.com/a/https:thing")
            .with_suffix("sig")
            .unwrap();
        assert_eq!(u.as_str(), "http://example.com/a/https:thing.sig");
    }

    #[test]
    fn with_suffix_filename_starting_with_colon() {
        let u = url("http://example.com/a/:odd").with_suffix("sig").unwrap();
        assert_eq!(u.as_str(), "http://example.com/a/:odd.sig");
    }
}
