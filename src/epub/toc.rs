//! Table-of-contents extraction for EPUB 3 navigation documents and EPUB 2
//! NCX files.
//!
//! Labels keep the original book text with Unicode whitespace collapsed;
//! hierarchy and fragment identifiers are preserved. Targets are resolved
//! against the path of the document that contains the link via
//! `crate::model::resolve_href`.

use crate::model::{resolve_href, Href, Target, TocNode};

use super::limits::Limits;
use super::xml::{collapse_whitespace, parse_document, Element, Node};
use crate::model::ReaderError;

/// Parse an EPUB 3 navigation document and return the `toc` nav tree.
///
/// Returns `Ok(None)` when the document has no `nav[epub:type=toc]` or the
/// resulting tree contains no usable entry with a target.
pub(crate) fn parse_nav_document(
    doc_path: &str,
    xml: &str,
    limits: Limits,
) -> Result<Option<Vec<TocNode>>, ReaderError> {
    let root = parse_document(xml, limits)?;
    let Some(nav) = root
        .all_elements()
        .into_iter()
        .find(|element| element.local() == "nav" && is_toc_nav(element))
    else {
        return Ok(None);
    };
    let Some(list) = find_ol(nav) else {
        return Ok(None);
    };
    let nodes = parse_nav_list(list, doc_path);
    if nodes.is_empty() {
        Ok(None)
    } else {
        Ok(Some(nodes))
    }
}

/// Parse an EPUB 2 NCX document and return the `navMap` tree.
pub(crate) fn parse_ncx_document(
    doc_path: &str,
    xml: &str,
    limits: Limits,
) -> Result<Option<Vec<TocNode>>, ReaderError> {
    let root = parse_document(xml, limits)?;
    let nav_map = if root.local() == "navMap" {
        Some(&root)
    } else {
        root.find_descendant("navMap")
    };
    let Some(nav_map) = nav_map else {
        return Ok(None);
    };
    let nodes = parse_nav_points(nav_map, doc_path);
    if nodes.is_empty() {
        Ok(None)
    } else {
        Ok(Some(nodes))
    }
}

fn is_toc_nav(element: &Element) -> bool {
    let has_epub_type_toc = element.attrs.iter().any(|(name, value)| {
        let (prefix, local) = match name.rsplit_once(':') {
            Some((prefix, local)) => (Some(prefix), local),
            None => (None, name.as_str()),
        };
        local == "type"
            && prefix.is_some_and(|prefix| prefix.eq_ignore_ascii_case("epub"))
            && value.split_whitespace().any(|token| token == "toc")
    });
    if has_epub_type_toc {
        return true;
    }
    element.attr("role").is_some_and(|value| {
        value
            .split_whitespace()
            .any(|token| token.eq_ignore_ascii_case("doc-toc"))
    })
}

fn find_ol(nav: &Element) -> Option<&Element> {
    nav.find_descendant("ol")
}

fn parse_nav_list(list: &Element, doc_path: &str) -> Vec<TocNode> {
    let mut nodes = Vec::new();
    for item in list.elements().filter(|element| element.local() == "li") {
        if let Some(node) = parse_nav_item(item, doc_path) {
            nodes.push(node);
        }
    }
    nodes
}

struct NavScan<'a> {
    label: Option<String>,
    target: Option<Target>,
    nested: Vec<&'a Element>,
}

fn parse_nav_item(item: &Element, doc_path: &str) -> Option<TocNode> {
    let mut scan = NavScan {
        label: None,
        target: None,
        nested: Vec::new(),
    };
    scan_nav_children(item, doc_path, &mut scan);
    let mut children = Vec::new();
    for nested in scan.nested {
        children.extend(parse_nav_list(nested, doc_path));
    }
    if scan.target.is_none() && children.is_empty() {
        return None;
    }
    Some(TocNode {
        label: scan.label.unwrap_or_default(),
        target: scan.target,
        children,
    })
}

fn scan_nav_children<'a>(element: &'a Element, doc_path: &str, scan: &mut NavScan<'a>) {
    for node in &element.children {
        match node {
            Node::Text(text) => {
                if scan.label.is_none() {
                    let collapsed = collapse_whitespace(text);
                    if !collapsed.is_empty() {
                        scan.label = Some(collapsed);
                    }
                }
            }
            Node::Element(child) => match child.local() {
                "ol" => scan.nested.push(child),
                "a" => scan_anchor(child, doc_path, scan),
                "span" => {
                    if scan.label.is_none() {
                        let text = collapse_whitespace(
                            &child.text_excluding(&["ol", "ul", "script", "style"]),
                        );
                        if !text.is_empty() {
                            scan.label = Some(text);
                        }
                    }
                    collect_nested_ols(child, &mut scan.nested);
                }
                "script" | "style" => {}
                _ => scan_nav_children(child, doc_path, scan),
            },
        }
    }
}

fn scan_anchor<'a>(anchor: &'a Element, doc_path: &str, scan: &mut NavScan<'a>) {
    if scan.target.is_none() {
        if let Some(href) = anchor.attr("href") {
            if let Href::Internal(target) = resolve_href(doc_path, href) {
                scan.target = Some(target);
            }
        }
    }
    if scan.label.is_none() {
        let text = collapse_whitespace(&anchor.text_excluding(&["ol", "ul", "script", "style"]));
        if !text.is_empty() {
            scan.label = Some(text);
        }
    }
    collect_nested_ols(anchor, &mut scan.nested);
}

fn collect_nested_ols<'a>(element: &'a Element, out: &mut Vec<&'a Element>) {
    for child in element.elements() {
        if child.local() == "ol" {
            out.push(child);
        } else if child.local() != "script" && child.local() != "style" {
            collect_nested_ols(child, out);
        }
    }
}

fn parse_nav_points(parent: &Element, doc_path: &str) -> Vec<TocNode> {
    let mut nodes = Vec::new();
    for point in parent
        .elements()
        .filter(|element| element.local() == "navPoint")
    {
        let label = point
            .elements()
            .find(|element| element.local() == "navLabel")
            .map(|nav_label| {
                let text = nav_label
                    .elements()
                    .find(|element| element.local() == "text")
                    .map_or_else(
                        || nav_label.all_text(),
                        |text| {
                            let direct = text.all_text();
                            if direct.trim().is_empty() {
                                nav_label.all_text()
                            } else {
                                direct
                            }
                        },
                    );
                collapse_whitespace(&text)
            })
            .unwrap_or_default();
        let target = point
            .elements()
            .find(|element| element.local() == "content")
            .and_then(|content| content.attr("src"))
            .and_then(|src| match resolve_href(doc_path, src) {
                Href::Internal(target) => Some(target),
                _ => None,
            });
        let children = parse_nav_points(point, doc_path);
        if target.is_none() && children.is_empty() {
            continue;
        }
        nodes.push(TocNode {
            label,
            target,
            children,
        });
    }
    nodes
}
