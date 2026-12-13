//! The `#[serde(..)]` attributes of a declared struct or enum, as far as they change how its
//! values are encoded: read when the type is declared, used by the wire codec (`wire` feature).
//!
//! Only what can be reproduced exactly is kept. Every other `serde` attribute is recorded as
//! unsupported, with its place in the source, so encoding the type fails with that place instead
//! of producing bytes a compiled `#[derive(Serialize, Deserialize)]` type would not.

use syn::spanned::Spanned;

use crate::diag::Span;

/// serde's `rename_all` rules.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RenameRule {
    Lower,
    Upper,
    Pascal,
    Camel,
    Snake,
    ScreamingSnake,
    Kebab,
    ScreamingKebab,
}

impl RenameRule {
    fn parse(s: &str) -> Option<RenameRule> {
        Some(match s {
            "lowercase" => RenameRule::Lower,
            "UPPERCASE" => RenameRule::Upper,
            "PascalCase" => RenameRule::Pascal,
            "camelCase" => RenameRule::Camel,
            "snake_case" => RenameRule::Snake,
            "SCREAMING_SNAKE_CASE" => RenameRule::ScreamingSnake,
            "kebab-case" => RenameRule::Kebab,
            "SCREAMING-KEBAB-CASE" => RenameRule::ScreamingKebab,
            _ => return None,
        })
    }

    /// The name of variant `v` (written in `PascalCase`) under this rule, as serde derives it.
    #[cfg_attr(not(feature = "wire"), allow(dead_code))] // read by the wire codec
    pub(crate) fn variant(self, v: &str) -> String {
        match self {
            RenameRule::Pascal => v.to_owned(),
            RenameRule::Lower => v.to_ascii_lowercase(),
            RenameRule::Upper => v.to_ascii_uppercase(),
            RenameRule::Camel => lower_first(v),
            RenameRule::Snake => {
                let mut out = String::new();
                for (i, ch) in v.char_indices() {
                    if i > 0 && ch.is_uppercase() {
                        out.push('_');
                    }
                    out.push(ch.to_ascii_lowercase());
                }
                out
            }
            RenameRule::ScreamingSnake => RenameRule::Snake.variant(v).to_ascii_uppercase(),
            RenameRule::Kebab => RenameRule::Snake.variant(v).replace('_', "-"),
            RenameRule::ScreamingKebab => RenameRule::ScreamingSnake.variant(v).replace('_', "-"),
        }
    }

    /// The name of field `f` (written in `snake_case`) under this rule, as serde derives it.
    #[cfg_attr(not(feature = "wire"), allow(dead_code))] // read by the wire codec
    pub(crate) fn field(self, f: &str) -> String {
        match self {
            RenameRule::Lower | RenameRule::Snake => f.to_owned(),
            RenameRule::Upper | RenameRule::ScreamingSnake => f.to_ascii_uppercase(),
            RenameRule::Pascal => {
                let mut out = String::new();
                let mut capitalize = true;
                for ch in f.chars() {
                    if ch == '_' {
                        capitalize = true;
                    } else if capitalize {
                        out.push(ch.to_ascii_uppercase());
                        capitalize = false;
                    } else {
                        out.push(ch);
                    }
                }
                out
            }
            RenameRule::Camel => lower_first(&RenameRule::Pascal.field(f)),
            RenameRule::Kebab => f.replace('_', "-"),
            RenameRule::ScreamingKebab => f.to_ascii_uppercase().replace('_', "-"),
        }
    }
}

#[cfg_attr(not(feature = "wire"), allow(dead_code))] // read by the wire codec
fn lower_first(s: &str) -> String {
    let mut chars = s.chars();
    match chars.next() {
        Some(c) => c.to_ascii_lowercase().to_string() + chars.as_str(),
        None => String::new(),
    }
}

/// A rule (or name) for serializing and one for deserializing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Both<T> {
    pub(crate) ser: Option<T>,
    pub(crate) de: Option<T>,
}

impl<T> Default for Both<T> {
    fn default() -> Self {
        Both {
            ser: None,
            de: None,
        }
    }
}

/// The attributes of one field.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct SerdeField {
    pub(crate) rename: Both<String>,
    pub(crate) aliases: Vec<String>,
    pub(crate) default: bool,
    pub(crate) skip_ser: bool,
    pub(crate) skip_de: bool,
}

/// The attributes of one variant.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct SerdeVariant {
    pub(crate) rename: Both<String>,
    pub(crate) aliases: Vec<String>,
    pub(crate) rename_all: Both<RenameRule>,
    pub(crate) fields: Vec<SerdeField>,
}

/// A `#[serde(..)]` attribute the wire codec does not reproduce, with where it is written.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct UnsupportedSerdeAttr {
    /// The attribute as written, e.g. `#[serde(flatten)]`.
    pub attr: String,
    /// Why it is not supported.
    pub reason: String,
    /// Where it is written.
    pub span: Span,
}

/// What the `#[serde(..)]` attributes of a struct or enum declaration (and of its fields and
/// variants) ask of an encoding.
///
/// Honoured: `rename`, `rename_all` and `rename_all_fields` (both the plain and the
/// `serialize`/`deserialize` forms), `alias`, `default` (bare), `skip`, `skip_serializing`,
/// `skip_deserializing` (on fields), `deny_unknown_fields`, `transparent`, and the attributes
/// that do not change the encoding (`bound`, `borrow`, `crate`, `expecting`). Everything else is
/// listed by [`SerdeAttrs::unsupported`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SerdeAttrs {
    pub(crate) rename_all: Both<RenameRule>,
    pub(crate) rename_all_fields: Both<RenameRule>,
    pub(crate) deny_unknown_fields: bool,
    pub(crate) default: bool,
    pub(crate) transparent: bool,
    /// The struct's fields, in order (empty when none has an attribute).
    pub(crate) fields: Vec<SerdeField>,
    /// The enum's variants, in order (empty when none has an attribute).
    pub(crate) variants: Vec<SerdeVariant>,
    unsupported: Vec<UnsupportedSerdeAttr>,
}

impl SerdeAttrs {
    /// The `serde` attributes the wire codec cannot reproduce exactly. A type with any cannot be
    /// encoded or decoded by it.
    pub fn unsupported(&self) -> &[UnsupportedSerdeAttr] {
        &self.unsupported
    }

    /// Whether the declaration has no `serde` attribute that changes its encoding.
    pub fn is_plain(&self) -> bool {
        *self == SerdeAttrs::default()
    }

    /// The attributes of field `i` of the struct.
    #[cfg_attr(not(feature = "wire"), allow(dead_code))] // read by the wire codec
    pub(crate) fn field(&self, i: usize) -> SerdeField {
        self.fields.get(i).cloned().unwrap_or_default()
    }

    /// The attributes of variant `i` of the enum.
    #[cfg_attr(not(feature = "wire"), allow(dead_code))] // read by the wire codec
    pub(crate) fn variant(&self, i: usize) -> SerdeVariant {
        self.variants.get(i).cloned().unwrap_or_default()
    }

    /// Reads the attributes of a struct or enum item.
    pub(crate) fn from_item(item: &syn::Item, derives_default: bool) -> SerdeAttrs {
        let mut out = SerdeAttrs::default();
        match item {
            syn::Item::Struct(s) => {
                read_container(&s.attrs, false, derives_default, &mut out);
                let fields: Vec<SerdeField> = s
                    .fields
                    .iter()
                    .map(|f| read_field(&f.attrs, &mut out.unsupported))
                    .collect();
                if out.transparent {
                    let kept = fields.iter().filter(|f| !(f.skip_ser && f.skip_de)).count();
                    if kept != 1 {
                        let span = attr_span(&s.attrs, "transparent");
                        out.unsupported.push(UnsupportedSerdeAttr {
                            attr: "#[serde(transparent)]".into(),
                            reason: "needs exactly one field that is not skipped".into(),
                            span,
                        });
                    }
                }
                if fields.iter().any(|f| *f != SerdeField::default()) {
                    out.fields = fields;
                }
            }
            syn::Item::Enum(e) => {
                read_container(&e.attrs, true, derives_default, &mut out);
                let variants: Vec<SerdeVariant> = e
                    .variants
                    .iter()
                    .map(|v| {
                        let mut var = read_variant(&v.attrs, &mut out.unsupported);
                        let fields: Vec<SerdeField> = v
                            .fields
                            .iter()
                            .map(|f| read_field(&f.attrs, &mut out.unsupported))
                            .collect();
                        if fields.iter().any(|f| *f != SerdeField::default()) {
                            var.fields = fields;
                        }
                        var
                    })
                    .collect();
                if variants.iter().any(|v| *v != SerdeVariant::default()) {
                    out.variants = variants;
                }
            }
            _ => {}
        }
        out
    }
}

fn span_of(s: proc_macro2::Span) -> Span {
    crate::lower::span_of(s)
}

fn attr_span(attrs: &[syn::Attribute], key: &str) -> Span {
    for a in attrs.iter().filter(|a| a.path().is_ident("serde")) {
        let mut found = None;
        let _ = a.parse_nested_meta(|meta| {
            if found.is_none() && meta.path.is_ident(key) {
                found = Some(span_of(meta.path.span()));
            }
            skip_value(&meta)
        });
        if let Some(s) = found {
            return s;
        }
    }
    Span::default()
}

/// Consumes whatever follows a key (`= value` or `(..)`).
fn skip_value(meta: &syn::meta::ParseNestedMeta<'_>) -> syn::Result<()> {
    if meta.input.peek(syn::Token![=]) {
        let _: syn::Expr = meta.value()?.parse()?;
    } else if meta.input.peek(syn::token::Paren) {
        let content;
        syn::parenthesized!(content in meta.input);
        let _: proc_macro2::TokenStream = content.parse()?;
    }
    Ok(())
}

fn string_value(meta: &syn::meta::ParseNestedMeta<'_>) -> syn::Result<String> {
    let s: syn::LitStr = meta.value()?.parse()?;
    Ok(s.value())
}

/// `key = "x"` or `key(serialize = "a", deserialize = "b")`.
fn both_strings(meta: &syn::meta::ParseNestedMeta<'_>) -> syn::Result<Both<String>> {
    if meta.input.peek(syn::Token![=]) {
        let s = string_value(meta)?;
        return Ok(Both {
            ser: Some(s.clone()),
            de: Some(s),
        });
    }
    let mut out = Both::default();
    meta.parse_nested_meta(|inner| {
        if inner.path.is_ident("serialize") {
            out.ser = Some(string_value(&inner)?);
            Ok(())
        } else if inner.path.is_ident("deserialize") {
            out.de = Some(string_value(&inner)?);
            Ok(())
        } else {
            Err(inner.error("expected `serialize` or `deserialize`"))
        }
    })?;
    Ok(out)
}

fn both_rules(meta: &syn::meta::ParseNestedMeta<'_>) -> syn::Result<Both<RenameRule>> {
    let names = both_strings(meta)?;
    let rule = |n: Option<String>| -> syn::Result<Option<RenameRule>> {
        match n {
            None => Ok(None),
            Some(n) => RenameRule::parse(&n)
                .map(Some)
                .ok_or_else(|| meta.error(format!("unknown rename rule `{n}`"))),
        }
    };
    Ok(Both {
        ser: rule(names.ser)?,
        de: rule(names.de)?,
    })
}

/// Reads every `#[serde(..)]` of `attrs`, calling `known` for each key; a key `known` does not
/// take (returns `Ok(false)`), or one that cannot be read, is recorded as unsupported.
fn read_attrs(
    attrs: &[syn::Attribute],
    unsupported: &mut Vec<UnsupportedSerdeAttr>,
    mut known: impl FnMut(&syn::meta::ParseNestedMeta<'_>, &str) -> syn::Result<bool>,
) {
    for a in attrs.iter().filter(|a| a.path().is_ident("serde")) {
        let mut found = Vec::new();
        let res = a.parse_nested_meta(|meta| {
            let key = meta
                .path
                .get_ident()
                .map(|i| i.to_string())
                .unwrap_or_default();
            let span = span_of(meta.path.span());
            match known(&meta, &key) {
                Ok(true) => Ok(()),
                Ok(false) => {
                    found.push(UnsupportedSerdeAttr {
                        attr: format!("#[serde({key})]"),
                        reason: "the wire codec does not reproduce it".into(),
                        span,
                    });
                    skip_value(&meta)
                }
                Err(e) => {
                    found.push(UnsupportedSerdeAttr {
                        attr: format!("#[serde({key})]"),
                        reason: e.to_string(),
                        span,
                    });
                    skip_value(&meta)
                }
            }
        });
        if let Err(e) = res {
            found.push(UnsupportedSerdeAttr {
                attr: "#[serde(..)]".into(),
                reason: format!("cannot be read: {e}"),
                span: span_of(a.span()),
            });
        }
        unsupported.extend(found);
    }
}

fn read_container(
    attrs: &[syn::Attribute],
    is_enum: bool,
    derives_default: bool,
    out: &mut SerdeAttrs,
) {
    let mut rename_all = Both::default();
    let mut rename_all_fields = Both::default();
    let (mut deny, mut default, mut transparent) = (false, false, false);
    read_attrs(attrs, &mut out.unsupported, |meta, key| {
        Ok(match key {
            // The type's own name is not part of either encoding.
            "rename" => {
                both_strings(meta)?;
                true
            }
            "rename_all" => {
                rename_all = both_rules(meta)?;
                true
            }
            "rename_all_fields" if is_enum => {
                rename_all_fields = both_rules(meta)?;
                true
            }
            "deny_unknown_fields" => {
                deny = true;
                true
            }
            "default" if meta.input.peek(syn::Token![=]) => false,
            "default" if !derives_default => {
                return Err(meta.error("needs `#[derive(Default)]` on the type"));
            }
            "default" => {
                default = true;
                true
            }
            "transparent" if !is_enum => {
                transparent = true;
                true
            }
            "bound" | "crate" | "expecting" => {
                skip_value(meta)?;
                true
            }
            _ => false,
        })
    });
    out.rename_all = rename_all;
    out.rename_all_fields = rename_all_fields;
    out.deny_unknown_fields = deny;
    out.default = default;
    out.transparent = transparent;
}

fn read_field(attrs: &[syn::Attribute], unsupported: &mut Vec<UnsupportedSerdeAttr>) -> SerdeField {
    let mut f = SerdeField::default();
    read_attrs(attrs, unsupported, |meta, key| {
        Ok(match key {
            "rename" => {
                let b = both_strings(meta)?;
                if b.ser.is_some() {
                    f.rename.ser = b.ser;
                }
                if b.de.is_some() {
                    f.rename.de = b.de;
                }
                true
            }
            "alias" => {
                f.aliases.push(string_value(meta)?);
                true
            }
            "default" if meta.input.peek(syn::Token![=]) => false,
            "default" => {
                f.default = true;
                true
            }
            "skip" => {
                f.skip_ser = true;
                f.skip_de = true;
                true
            }
            "skip_serializing" => {
                f.skip_ser = true;
                true
            }
            "skip_deserializing" => {
                f.skip_de = true;
                true
            }
            "bound" | "borrow" => {
                skip_value(meta)?;
                true
            }
            _ => false,
        })
    });
    f
}

fn read_variant(
    attrs: &[syn::Attribute],
    unsupported: &mut Vec<UnsupportedSerdeAttr>,
) -> SerdeVariant {
    let mut v = SerdeVariant::default();
    read_attrs(attrs, unsupported, |meta, key| {
        Ok(match key {
            "rename" => {
                let b = both_strings(meta)?;
                if b.ser.is_some() {
                    v.rename.ser = b.ser;
                }
                if b.de.is_some() {
                    v.rename.de = b.de;
                }
                true
            }
            "alias" => {
                v.aliases.push(string_value(meta)?);
                true
            }
            "rename_all" => {
                v.rename_all = both_rules(meta)?;
                true
            }
            "bound" => {
                skip_value(meta)?;
                true
            }
            _ => false,
        })
    });
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rules_match_serde() {
        assert_eq!(RenameRule::Snake.variant("VeryTasty"), "very_tasty");
        assert_eq!(RenameRule::Camel.variant("VeryTasty"), "veryTasty");
        assert_eq!(
            RenameRule::ScreamingKebab.variant("VeryTasty"),
            "VERY-TASTY"
        );
        assert_eq!(RenameRule::Camel.field("very_tasty"), "veryTasty");
        assert_eq!(RenameRule::Pascal.field("very_tasty"), "VeryTasty");
        assert_eq!(RenameRule::Kebab.field("very_tasty"), "very-tasty");
        assert_eq!(RenameRule::Upper.field("very_tasty"), "VERY_TASTY");
    }

    fn attrs(src: &str) -> SerdeAttrs {
        let item: syn::Item = syn::parse_str(src).unwrap();
        SerdeAttrs::from_item(&item, src.contains("Default"))
    }

    #[test]
    fn reads_supported_and_records_the_rest() {
        let a = attrs(
            r#"#[serde(rename_all = "camelCase", deny_unknown_fields)]
            struct S { #[serde(rename = "id", alias = "ident")] a_b: i64,
                       #[serde(skip_serializing_if = "Option::is_none")] c: Option<i64>,
                       #[serde(flatten)] d: T }"#,
        );
        assert_eq!(a.rename_all.ser, Some(RenameRule::Camel));
        assert!(a.deny_unknown_fields);
        assert_eq!(a.field(0).rename.ser.as_deref(), Some("id"));
        assert_eq!(a.field(0).aliases, vec!["ident".to_string()]);
        let un: Vec<&str> = a.unsupported().iter().map(|u| u.attr.as_str()).collect();
        assert_eq!(
            un,
            vec!["#[serde(skip_serializing_if)]", "#[serde(flatten)]"]
        );
        assert_eq!(a.unsupported()[1].span.line, 4);
        let tagged = attrs(r#"#[serde(tag = "type")] enum E { A }"#);
        assert_eq!(tagged.unsupported().len(), 1);
        let plain = attrs("#[derive(Clone)] struct S { a: i64 }");
        assert!(plain.is_plain());
    }
}
