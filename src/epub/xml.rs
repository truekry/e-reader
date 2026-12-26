//! Small XML DOM built on `quick-xml`.
//!
//! Only the features needed for EPUB metadata are implemented: element names
//! (qualified and local), decoded attribute values, text with entity
//! references and nested elements. DTDs are ignored: external entities are
//! never loaded and undeclared entity references are kept as literal text.
//!
//! The parser enforces `limits.max_xml_depth` on every start/empty element so
//! deeply nested hostile documents fail with `LimitExceeded` before recursion
//! can exhaust the stack.

use quick_xml::events::{BytesStart, Event};
use quick_xml::reader::Reader;

use super::limits::{limit_error, LimitKind, Limits};
use crate::model::ReaderError;

#[derive(Clone, Debug)]
pub(crate) enum Node {
    Element(Element),
    Text(String),
}

#[derive(Clone, Debug)]
pub(crate) struct Element {
    /// Qualified name as written in the document (e.g. `dc:title`).
    pub name: String,
    /// Attributes with qualified names and entity-decoded values.
    pub attrs: Vec<(String, String)>,
    pub children: Vec<Node>,
}

impl Element {
    pub(crate) fn local(&self) -> &str {
        local_name(&self.name)
    }

    /// Attribute by exact qualified name.
    pub(crate) fn attr(&self, name: &str) -> Option<&str> {
        self.attrs
            .iter()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.as_str())
    }

    pub(crate) fn elements(&self) -> impl Iterator<Item = &Element> {
        self.children.iter().filter_map(|node| match node {
            Node::Element(element) => Some(element),
            Node::Text(_) => None,
        })
    }

    pub(crate) fn child(&self, local: &str) -> Option<&Element> {
        self.elements().find(|element| element.local() == local)
    }

    /// First descendant (excluding `self`) with the given local name.
    pub(crate) fn find_descendant(&self, local: &str) -> Option<&Element> {
        for child in self.elements() {
            if child.local() == local {
                return Some(child);
            }
            if let Some(found) = child.find_descendant(local) {
                return Some(found);
            }
        }
        None
    }

    /// All elements in document order, starting with `self`.
    pub(crate) fn all_elements(&self) -> Vec<&Element> {
        let mut out = Vec::new();
        self.collect_elements(&mut out);
        out
    }

    fn collect_elements<'a>(&'a self, out: &mut Vec<&'a Element>) {
        out.push(self);
        for child in self.elements() {
            child.collect_elements(out);
        }
    }

    /// Concatenated text of all descendant text nodes in document order.
    pub(crate) fn all_text(&self) -> String {
        self.text_excluding(&[])
    }

    /// Text of all descendants, skipping subtrees whose local name is in
    /// `skip`.
    pub(crate) fn text_excluding(&self, skip: &[&str]) -> String {
        let mut out = String::new();
        self.collect_text(skip, &mut out);
        out
    }

    fn collect_text(&self, skip: &[&str], out: &mut String) {
        for node in &self.children {
            match node {
                Node::Text(text) => out.push_str(text),
                Node::Element(element) => {
                    if !skip.contains(&element.local()) {
                        element.collect_text(skip, out);
                    }
                }
            }
        }
    }
}

/// Local part of a qualified XML name.
pub(crate) fn local_name(qname: &str) -> &str {
    qname.rsplit_once(':').map_or(qname, |(_, local)| local)
}

fn xml_error(detail: impl Into<String>) -> ReaderError {
    ReaderError::xml(detail)
}

/// Parse an XML document into a small DOM tree.
pub(crate) fn parse_document(xml: &str, limits: Limits) -> Result<Element, ReaderError> {
    let mut reader = Reader::from_str(xml);
    {
        let config = reader.config_mut();
        // Tolerate bare ampersands in text; real XML errors still fail.
        config.allow_dangling_amp = true;
        config.expand_empty_elements = false;
        config.check_end_names = true;
    }

    let mut stack: Vec<Element> = Vec::new();
    let mut root: Option<Element> = None;

    loop {
        let event = reader
            .read_event()
            .map_err(|error| xml_error(error.to_string()))?;
        match event {
            Event::Start(start) => {
                check_depth(stack.len() + 1, limits)?;
                stack.push(element_from_start(&start)?);
            }
            Event::Empty(start) => {
                check_depth(stack.len() + 1, limits)?;
                let element = element_from_start(&start)?;
                attach(&mut stack, &mut root, element)?;
            }
            Event::End(_) => {
                let element = stack
                    .pop()
                    .ok_or_else(|| xml_error("unmatched closing tag"))?;
                attach(&mut stack, &mut root, element)?;
            }
            Event::Text(text) => {
                let decoded = text.xml10_content();
                push_text(&mut stack, &decoded);
            }
            Event::CData(data) => {
                let decoded = data.xml10_content();
                push_text(&mut stack, &decoded);
            }
            Event::GeneralRef(reference) => {
                let raw: &str = &reference;
                let mut text = String::new();
                match decode_entity(raw) {
                    Some(ch) => text.push(ch),
                    None => {
                        text.push('&');
                        text.push_str(raw);
                        text.push(';');
                    }
                }
                push_text(&mut stack, &text);
            }
            Event::Eof => break,
            Event::Comment(_) | Event::Decl(_) | Event::PI(_) | Event::DocType(_) => {}
        }
    }

    if !stack.is_empty() {
        return Err(xml_error("unexpected end of XML document"));
    }
    root.ok_or_else(|| xml_error("empty XML document"))
}

fn check_depth(depth: usize, limits: Limits) -> Result<(), ReaderError> {
    if depth > limits.max_xml_depth {
        Err(limit_error(&limits, LimitKind::XmlDepth))
    } else {
        Ok(())
    }
}

fn element_from_start(start: &BytesStart<'_>) -> Result<Element, ReaderError> {
    let name = start.name().0.to_owned();
    let mut attrs = Vec::new();
    for attribute in start.attributes() {
        let attribute = attribute.map_err(|error| xml_error(error.to_string()))?;
        let key = attribute.key.0.to_owned();
        let value = decode_attr_entities(attribute.value.as_ref());
        attrs.push((key, value));
    }
    Ok(Element {
        name,
        attrs,
        children: Vec::new(),
    })
}

fn attach(
    stack: &mut [Element],
    root: &mut Option<Element>,
    element: Element,
) -> Result<(), ReaderError> {
    if let Some(parent) = stack.last_mut() {
        parent.children.push(Node::Element(element));
        Ok(())
    } else if root.is_some() {
        Err(xml_error("multiple root elements"))
    } else {
        *root = Some(element);
        Ok(())
    }
}

fn push_text(stack: &mut [Element], text: &str) {
    let Some(parent) = stack.last_mut() else {
        return;
    };
    if text.is_empty() {
        return;
    }
    if let Some(Node::Text(existing)) = parent.children.last_mut() {
        existing.push_str(text);
    } else {
        parent.children.push(Node::Text(text.to_owned()));
    }
}

/// Decode `&...;` references inside an attribute value.
///
/// Unknown references are kept literally; this is lenient towards HTML named
/// entities (`&nbsp;` and friends) that appear in hand-written EPUBs.
pub(crate) fn decode_attr_entities(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut rest = raw;
    while let Some(amp) = rest.find('&') {
        out.push_str(&rest[..amp]);
        let after = &rest[amp + 1..];
        if let Some(semi) = after.find(';') {
            let name = &after[..semi];
            if !name.is_empty()
                && name.len() <= 32
                && !name
                    .chars()
                    .any(|ch| ch.is_whitespace() || ch == '&' || ch == '<')
            {
                if let Some(ch) = decode_entity(name) {
                    out.push(ch);
                    rest = &after[semi + 1..];
                    continue;
                }
            }
        }
        out.push('&');
        rest = after;
    }
    out.push_str(rest);
    out
}

/// Resolve a named HTML entity or numeric character reference (without the
/// surrounding `&` and `;`).
pub(crate) fn decode_entity(name: &str) -> Option<char> {
    if let Some(number) = name.strip_prefix('#') {
        let code = if let Some(hex) = number
            .strip_prefix('x')
            .or_else(|| number.strip_prefix('X'))
        {
            u32::from_str_radix(hex, 16).ok()?
        } else {
            number.parse::<u32>().ok()?
        };
        return char::from_u32(code).filter(|ch| *ch != '\0');
    }
    let ch = match name {
        "amp" => '&',
        "lt" => '<',
        "gt" => '>',
        "quot" => '"',
        "apos" => '\'',
        "nbsp" => '\u{00A0}',
        "ensp" => '\u{2002}',
        "emsp" => '\u{2003}',
        "thinsp" => '\u{2009}',
        "shy" => '\u{00AD}',
        "ndash" => '\u{2013}',
        "mdash" => '\u{2014}',
        "hellip" => '\u{2026}',
        "lsquo" => '\u{2018}',
        "rsquo" => '\u{2019}',
        "sbquo" => '\u{201A}',
        "ldquo" => '\u{201C}',
        "rdquo" => '\u{201D}',
        "bdquo" => '\u{201E}',
        "laquo" => '\u{00AB}',
        "raquo" => '\u{00BB}',
        "middot" => '\u{00B7}',
        "bull" => '\u{2022}',
        "copy" => '\u{00A9}',
        "reg" => '\u{00AE}',
        "trade" => '\u{2122}',
        "deg" => '\u{00B0}',
        "plusmn" => '\u{00B1}',
        "times" => '\u{00D7}',
        "divide" => '\u{00F7}',
        "euro" => '\u{20AC}',
        "pound" => '\u{00A3}',
        "yen" => '\u{00A5}',
        "cent" => '\u{00A2}',
        "szlig" => '\u{00DF}',
        "auml" => '\u{00E4}',
        "ouml" => '\u{00F6}',
        "uuml" => '\u{00FC}',
        "Auml" => '\u{00C4}',
        "Ouml" => '\u{00D6}',
        "Uuml" => '\u{00DC}',
        "eacute" => '\u{00E9}',
        "egrave" => '\u{00E8}',
        "ecirc" => '\u{00EA}',
        "agrave" => '\u{00E0}',
        "acirc" => '\u{00E2}',
        "ccedil" => '\u{00E7}',
        "Eacute" => '\u{00C9}',
        "Egrave" => '\u{00C8}',
        "Agrave" => '\u{00C0}',
        "Ccedil" => '\u{00C7}',
        "iacute" => '\u{00ED}',
        "oacute" => '\u{00F3}',
        "uacute" => '\u{00FA}',
        "ntilde" => '\u{00F1}',
        "iexcl" => '\u{00A1}',
        "iquest" => '\u{00BF}',
        _ => return None,
    };
    Some(ch)
}

/// Collapse every run of Unicode whitespace to one space and trim.
pub(crate) fn collapse_whitespace(text: &str) -> String {
    let mut out = String::new();
    for word in text.split_whitespace() {
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(word);
    }
    out
}

/// Decode XML/XHTML bytes into text without ever failing.
///
/// - UTF-8 (with optional BOM) is decoded strictly, invalid sequences become
///   U+FFFD (lossy).
/// - UTF-16 with a BOM is transcoded.
/// - Any other declared encoding (e.g. `encoding="iso-8859-1"`) is not
///   transcoded because the `encoding` feature of quick-xml is not enabled;
///   such bytes are treated as UTF-8 lossily.
pub(crate) fn decode_text(bytes: &[u8]) -> String {
    if let Some(rest) = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]) {
        return String::from_utf8_lossy(rest).into_owned();
    }
    if bytes.starts_with(&[0xFF, 0xFE, 0x00, 0x00]) {
        // UTF-32 LE BOM: unsupported, fall through to lossy UTF-8.
    } else if let Some(rest) = bytes.strip_prefix(&[0xFF, 0xFE]) {
        return decode_utf16(rest, true);
    }
    if let Some(rest) = bytes.strip_prefix(&[0xFE, 0xFF]) {
        return decode_utf16(rest, false);
    }
    String::from_utf8_lossy(bytes).into_owned()
}

fn decode_utf16(bytes: &[u8], little_endian: bool) -> String {
    let units: Vec<u16> = bytes
        .as_chunks::<2>()
        .0
        .iter()
        .map(|pair| {
            if little_endian {
                u16::from_le_bytes(*pair)
            } else {
                u16::from_be_bytes(*pair)
            }
        })
        .collect();
    let mut text = String::from_utf16_lossy(&units);
    if bytes.len() % 2 == 1 {
        let replacement = char::REPLACEMENT_CHARACTER;
        if !text.ends_with(replacement) {
            text.push(replacement);
        }
    }
    text
}
