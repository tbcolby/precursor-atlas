//! Reads OpenStreetMap's XML, the kind that ends in `.osm`.

use std::borrow::Cow;

use crate::feed::*;

type List<'a> = Vec<(&'a str, Cow<'a, str>)>;

/// One tag of XML: its name, what is in it, and whether it closes itself.
enum Mark<'a> {
    Open(&'a str, List<'a>, bool),
    Close(&'a str),
}

fn unescape(s: &str) -> Result<Cow<'_, str>, String> {
    if !s.contains('&') {
        return Ok(s.into());
    }
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        rest = &rest[i + 1..];
        let end = rest.find(';').ok_or("an & without its ;")?;
        let name = &rest[..end];
        rest = &rest[end + 1..];
        let code = |t: &str, base| u32::from_str_radix(t, base).ok().and_then(char::from_u32);
        out.push(match name {
            "amp" => '&',
            "lt" => '<',
            "gt" => '>',
            "quot" => '"',
            "apos" => '\'',
            _ => match name.strip_prefix("#x").map(|h| code(h, 16)).or_else(|| name.strip_prefix('#').map(|d| code(d, 10))) {
                Some(Some(c)) => c,
                _ => return Err(format!("&{name}; isn't known")),
            },
        });
    }
    out.push_str(rest);
    Ok(out.into())
}

fn marks<'a>(text: &'a str, mut f: impl FnMut(Mark<'a>) -> Result<(), String>) -> Result<(), String> {
    let mut at = 0;
    let line = |at: usize| text[..at].matches('\n').count() + 1;
    let fail = |at: usize, why: &str| Err(format!("line {}: {why}", line(at)));
    while let Some(i) = text[at..].find('<') {
        let start = at + i;
        let rest = &text[start..];
        let skip = [("<!--", "-->"), ("<?", "?>"), ("<!", ">")].iter().find(|s| rest.starts_with(s.0));
        if let Some((_, end)) = skip {
            match rest.find(end) {
                Some(n) => at = start + n + end.len(),
                None => return fail(start, "a comment has no end"),
            }
            continue;
        }
        // The end of the tag, but not a > inside quotes.
        let mut quote = None;
        let mut end = None;
        for (i, b) in rest.bytes().enumerate() {
            match (quote, b) {
                (Some(q), _) if q == b => quote = None,
                (None, b'"' | b'\'') => quote = Some(b),
                (None, b'>') => {
                    end = Some(i);
                    break;
                }
                _ => {}
            }
        }
        let Some(end) = end else { return fail(start, "the file ends in the middle") };
        at = start + end + 1;
        let body = &rest[1..end];
        let done = if let Some(name) = body.strip_prefix('/') {
            f(Mark::Close(name.trim()))
        } else {
            let (body, alone) = body.strip_suffix('/').map_or((body, false), |b| (b, true));
            let name = body.split_whitespace().next().unwrap_or("");
            let mut left = body.trim_start()[name.len()..].trim_start();
            let mut list = Vec::new();
            while !left.is_empty() {
                let Some((key, more)) = left.split_once('=') else { return fail(start, "an attribute has no value") };
                let more = more.trim_start();
                let q = more.chars().next().filter(|c| matches!(c, '"' | '\''));
                let Some((value, more)) = q.and_then(|q| more[1..].split_once(q)) else { return fail(start, "a value has no quotes") };
                match unescape(value) {
                    Ok(v) => list.push((key.trim(), v)),
                    Err(e) => return fail(start, &e),
                }
                left = more.trim_start();
            }
            f(Mark::Open(name, list, alone))
        };
        if let Err(e) = done {
            return fail(start, &e);
        }
    }
    Ok(())
}

/// The whole text is in memory; what it says isn't.
pub struct Xml<'a>(pub std::borrow::Cow<'a, str>);

impl<'a> From<&'a str> for Xml<'a> {
    fn from(s: &'a str) -> Self { Self(s.into()) }
}

impl Feed for Xml<'_> {
    fn pass(&mut self, want: Want, each: &mut dyn FnMut(Item) -> Result<(), String>) -> Result<(), String> {
        let mut now: Option<Item> = None;
        let (mut root, mut ended) = (false, false);
        let wanted = |i: &Item| match i {
            Item::Bounds(_) => true,
            Item::Node { .. } => want.nodes,
            Item::Way { .. } => want.ways,
            Item::Relation { .. } => want.relations,
        };
        marks(&self.0, |m| {
            let done = |now: &mut Option<Item>| now.take().filter(wanted);
            match m {
                Mark::Close(name) => {
                    ended |= name == "osm";
                    if matches!(name, "node" | "way" | "relation") {
                        if let Some(i) = done(&mut now) {
                            each(i)?;
                        }
                    }
                }
                Mark::Open(name, list, alone) => {
                    let get = |k: &str| list.iter().find(|a| a.0 == k).map(|a| &*a.1);
                    let need = |k: &str| get(k).ok_or(format!("<{name}> has no {k}"));
                    let id = |k: &str| need(k)?.parse::<i64>().map_err(|_| format!("{k} of <{name}> isn't a number"));
                    let degrees = |k: &str| need(k)?.parse::<f64>().ok().filter(|v| v.is_finite()).ok_or(format!("{k} of <{name}> isn't a number"));
                    if !root && name != "osm" {
                        return Err("this isn't an OpenStreetMap file".into());
                    }
                    match name {
                        "osm" => (root, ended) = (true, alone),
                        "bounds" => each(Item::Bounds([degrees("minlon")?, degrees("minlat")?, degrees("maxlon")?, degrees("maxlat")?]))?,
                        // What was taken away since.
                        "node" | "way" | "relation" if get("action") == Some("delete") || get("visible") == Some("false") => now = None,
                        "node" => now = Some(Item::Node { id: id("id")?, lon: degrees("lon")?, lat: degrees("lat")?, tags: Tags::default() }),
                        "way" => now = Some(Item::Way { id: id("id")?, nodes: Vec::new(), tags: Tags::default() }),
                        "relation" => now = Some(Item::Relation { id: id("id")?, members: Vec::new(), tags: Tags::default() }),
                        "nd" => {
                            let n = id("ref")?;
                            if let Some(Item::Way { nodes, .. }) = &mut now {
                                if nodes.last() != Some(&n) {
                                    nodes.push(n);
                                }
                            }
                        }
                        "member" => {
                            let sort = match need("type")? {
                                "node" => Some(Sort::Node),
                                "way" => Some(Sort::Way),
                                "relation" => Some(Sort::Relation),
                                _ => None,
                            };
                            let (id, role) = (id("ref")?, get("role").unwrap_or("").to_string());
                            if let (Some(Item::Relation { members, .. }), Some(sort)) = (&mut now, sort) {
                                members.push(Member { sort, id, role });
                            }
                        }
                        "tag" => {
                            let (k, v) = (need("k")?, need("v")?);
                            if let (Some(Item::Node { tags, .. } | Item::Way { tags, .. } | Item::Relation { tags, .. }), Some(k)) = (&mut now, key(k)) {
                                tags.put(k, v.to_string());
                            }
                        }
                        _ => {}
                    }
                    if alone && matches!(name, "node" | "way" | "relation") {
                        if let Some(i) = done(&mut now) {
                            each(i)?;
                        }
                    }
                }
            }
            Ok(())
        })?;
        if !root {
            return Err("this isn't an OpenStreetMap file".into());
        }
        if !ended {
            return Err("the file ends too early".into());
        }
        Ok(())
    }
}
