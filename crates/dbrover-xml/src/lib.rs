//! XML that a server or a bucket sent, read with a limit on how deep it goes: SQL Server's query
//! plans, S3's and Azure's listings.
//!
//! roxmltree calls itself for each element inside another, with no limit, so a few kilobytes of
//! `<a><a><a>…` use up the stack, which ends the program. [`parse`] finds out how deep a text
//! goes, without calling itself, before roxmltree reads it.

mod markup;

use markup::{Markup, MarkupReader};
pub use roxmltree::{Document, Node};

/// How many elements may be inside each other: a query plan of about a hundred steps, each inside
/// the one before, which is more than a JSON plan may have (serde_json stops at 128 levels). A
/// debug build uses up a thread's 2 MB of stack somewhere between this and 500.
pub const MAX_DEPTH: usize = 200;

/// Why a text wasn't read as XML.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum XmlError {
    #[error("more than {MAX_DEPTH} elements are inside each other")]
    TooDeep,
    #[error(transparent)]
    Malformed(#[from] roxmltree::Error),
}

/// `text` as a document.
///
/// # Errors
///
/// [`XmlError::TooDeep`] past [`MAX_DEPTH`], and [`XmlError::Malformed`] if `text` isn't
/// well-formed or declares a document type.
pub fn parse(text: &str) -> Result<Document<'_>, XmlError> {
    if is_too_deep(text) {
        return Err(XmlError::TooDeep);
    }
    Ok(Document::parse(text)?)
}

/// Whether roxmltree would go past [`MAX_DEPTH`] in `text`. Where `text` isn't well-formed
/// roxmltree stops, having gone no deeper than was counted up to there.
fn is_too_deep(text: &str) -> bool {
    let mut depth = 0_usize;
    for markup in MarkupReader::new(text) {
        match markup {
            Markup::Open => depth += 1,
            Markup::Close => depth = depth.saturating_sub(1),
            Markup::Other => {}
        }
        if depth > MAX_DEPTH {
            return true;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    fn nested(levels: usize, inside: &str) -> String {
        format!("{}{inside}{}", "<a>".repeat(levels), "</a>".repeat(levels))
    }

    /// The deepest element roxmltree found.
    fn depth_of(document: &Document<'_>) -> Option<usize> {
        document
            .descendants()
            .filter(Node::is_element)
            .map(|node| node.ancestors().filter(Node::is_element).count())
            .max()
    }

    #[test]
    fn reads_to_the_limit_and_refuses_more() {
        let deepest = nested(MAX_DEPTH, "");
        assert_eq!(depth_of(&parse(&deepest).unwrap()), Some(MAX_DEPTH));
        for levels in [MAX_DEPTH + 1, 100_000] {
            assert_eq!(
                parse(&nested(levels, "")).unwrap_err(),
                XmlError::TooDeep,
                "{levels}"
            );
        }
        assert_eq!(
            parse(&"<a>".repeat(100_000)).unwrap_err(),
            XmlError::TooDeep
        );
    }

    /// Each of these holds what looks like a tag, to a reader that doesn't follow XML's grammar.
    /// Taken for a closing one, it would hide a level.
    #[test]
    fn counts_the_levels_roxmltree_goes_through() {
        let of_no_depth = [
            "text > text",
            "<!-- </a></a> -->",
            "<!--> </a> -->",
            "<![CDATA[ </a></a> ]]>",
            "<?note </a></a> ?>",
            "<b/><b></b\n>",
        ];
        for inside in of_no_depth {
            let fits = nested(MAX_DEPTH - 1, inside);
            assert!(parse(&fits).is_ok(), "{inside}");
            let too_deep = nested(MAX_DEPTH + 1, inside);
            assert!(is_too_deep(&too_deep), "{inside}");
        }

        let tag = r#"<a b="/>" c='"/>'>"#;
        let text = |levels: usize| format!("{}{}", tag.repeat(levels), "</a>".repeat(levels));
        assert_eq!(depth_of(&parse(&text(MAX_DEPTH)).unwrap()), Some(MAX_DEPTH));
        assert!(is_too_deep(&text(MAX_DEPTH + 1)));
    }

    #[test]
    fn leaves_what_isnt_well_formed_to_roxmltree() {
        let malformed = [
            "",
            "plain",
            "<",
            "<a",
            "<a b=\"",
            "<!--",
            "<!x>",
            "<![CDATA[",
            "<a></a></a>",
            "<!DOCTYPE a [<!ENTITY b \"<c/>\">]><a>&b;</a>",
        ];
        for text in malformed {
            assert!(matches!(parse(text), Err(XmlError::Malformed(_))), "{text}");
        }
    }
}
