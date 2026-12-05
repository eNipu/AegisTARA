//! Validation and template binding for company library items.

use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;

use super::{Facet, ItemKind, ItemNode, LibraryError, LibraryItem, LibraryPack, PackMeta};

/// Largest encoded one-item company pack, in bytes.
pub const MAX_COMPANY_ITEM_BYTES: usize = 64 * 1024;
/// Most items stored in one company catalog.
pub const MAX_COMPANY_ITEMS: usize = 128;
/// Most distinct slots in one company template.
pub const MAX_COMPANY_SLOTS: usize = 8;
/// Pack ID shared by company items.
pub const PACK_ID: &str = "company-library";

/// Wraps an item in a company pack using its catalog UUID and source attribution.
///
/// # Errors
///
/// Returns an error for an invalid UUID, item, source, or oversized pack.
pub fn make_pack(
    id: &str,
    mut item: LibraryItem,
    sources: &str,
) -> Result<LibraryPack, LibraryError> {
    uuid::Uuid::parse_str(id)
        .map_err(|_| LibraryError::Invalid("company item id is not a UUID"))?;
    id.clone_into(&mut item.id);
    let pack = LibraryPack::new(
        PackMeta {
            id: PACK_ID.to_owned(),
            title: "Company library".to_owned(),
            pack_version: "1".to_owned(),
            license: "Company internal".to_owned(),
            sources: sources.to_owned(),
        },
        vec![item],
    )?;
    company_keys(&pack.items()[0])?;
    if pack.to_bytes().len() > MAX_COMPANY_ITEM_BYTES {
        return Err(LibraryError::Limit("company pack exceeds 64 KiB"));
    }
    Ok(pack)
}

/// Collects the distinct company template slot keys from node labels.
///
/// # Errors
///
/// Returns an error for malformed labels, a disallowed company item, or a limit violation.
pub fn slot_keys(item: &LibraryItem) -> Result<BTreeSet<String>, LibraryError> {
    super::check_tree(item)?;
    company_keys(item)
}

fn company_keys(item: &LibraryItem) -> Result<BTreeSet<String>, LibraryError> {
    if item.kind == ItemKind::System {
        return Err(LibraryError::Invalid(
            "company system items are unsupported",
        ));
    }
    for facet in [Facet::Interface, Facet::Asset, Facet::Attack] {
        if item
            .facets
            .get(&facet)
            .is_some_and(|values| values.len() > 8)
        {
            return Err(LibraryError::Limit("too many company facet values"));
        }
    }
    let mut keys = BTreeSet::new();
    let mut pending = vec![&item.tree];
    while let Some(node) = pending.pop() {
        if !node.needs.is_empty() {
            return Err(LibraryError::Invalid(
                "company nodes cannot have needs keys",
            ));
        }
        for (_, key) in label_slots(&node.label)? {
            if item.kind != ItemKind::Template {
                return Err(LibraryError::Invalid("company slots require a template"));
            }
            keys.insert(key.to_owned());
            if keys.len() > MAX_COMPANY_SLOTS {
                return Err(LibraryError::Limit("too many company slots"));
            }
        }
        pending.extend(&node.children);
    }
    if item.kind == ItemKind::Template && keys.is_empty() {
        return Err(LibraryError::Invalid("company template has no slots"));
    }
    Ok(keys)
}

fn label_slots(label: &str) -> Result<Vec<(Range<usize>, &str)>, LibraryError> {
    const MALFORMED: LibraryError = LibraryError::Invalid("malformed company slot");
    let mut slots = Vec::new();
    let mut offset = 0;
    while let Some(start) = label.as_bytes()[offset..]
        .windows(2)
        .position(|pair| pair == b"{{" || pair == b"}}")
    {
        let start = offset + start;
        if label[start..].starts_with("}}") {
            return Err(MALFORMED);
        }
        let body = &label[start + 2..];
        let (key, rest) = body.split_once("}}").ok_or(MALFORMED)?;
        if !super::is_template_key(key) || rest.starts_with('}') {
            return Err(MALFORMED);
        }
        offset = start + 4 + key.len();
        slots.push((start..offset, key));
    }
    Ok(slots)
}

/// Replaces company template slots with plain text.
///
/// # Errors
///
/// Returns an error for invalid items, mismatched bindings, or invalid expanded labels.
pub fn bind_slots(
    item: &LibraryItem,
    values: &BTreeMap<String, String>,
) -> Result<LibraryItem, LibraryError> {
    let keys = slot_keys(item)?;
    if !keys.iter().eq(values.keys()) {
        return Err(LibraryError::Invalid(
            "company slot bindings must match the slots",
        ));
    }
    for value in values.values() {
        if value.is_empty() || value.contains(['{', '}']) || value.chars().any(char::is_control) {
            return Err(LibraryError::Invalid("invalid company slot value"));
        }
        super::check_text(value, 64, "company slot value is too long")?;
    }
    let mut expanded = item.clone();
    let mut pending: Vec<&mut ItemNode> = vec![&mut expanded.tree];
    while let Some(node) = pending.pop() {
        let mut label = String::new();
        let mut offset = 0;
        for (span, key) in label_slots(&node.label)? {
            label.push_str(&node.label[offset..span.start]);
            label.push_str(
                values
                    .get(key)
                    .ok_or(LibraryError::Invalid("missing company slot binding"))?,
            );
            offset = span.end;
        }
        label.push_str(&node.label[offset..]);
        node.label = label;
        pending.extend(&mut node.children);
    }
    super::check_tree(&expanded)?;
    Ok(expanded)
}
