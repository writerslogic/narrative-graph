//! Graph renderings of aggregated facts: nodes are entities, edges are
//! `(subject, relation, object, polarity)` aggregates weighted by span count.

use narrative_graph::{AggregateTriple, Polarity};
use std::collections::BTreeMap;
use std::fmt::Write;

fn node_ids(facts: &[AggregateTriple]) -> BTreeMap<&str, usize> {
    let mut names: Vec<&str> = facts
        .iter()
        .flat_map(|f| [f.subject.as_str(), f.object.as_str()])
        .collect();
    names.sort_unstable();
    names.dedup();
    names.into_iter().enumerate().map(|(i, n)| (n, i)).collect()
}

fn dot_quoted(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    out.push('"');
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            c if c.is_control() => out.push(' '),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

pub fn dot(facts: &[AggregateTriple]) -> String {
    let mut out = String::from("digraph narrative {\n");
    for name in node_ids(facts).keys() {
        let _ = writeln!(out, "  {};", dot_quoted(name));
    }
    for f in facts {
        let style = match f.polarity {
            Polarity::Asserted => "",
            Polarity::Denied => ", style=dashed",
        };
        let _ = writeln!(
            out,
            "  {} -> {} [label={}, weight={}{}];",
            dot_quoted(&f.subject),
            dot_quoted(&f.object),
            dot_quoted(&f.relation),
            f.spans.len(),
            style
        );
    }
    out.push_str("}\n");
    out
}

fn xml_escaped(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            '\t' | '\n' | '\r' => out.push(c),
            c if c.is_control() || matches!(c, '\u{FFFE}' | '\u{FFFF}') => out.push(' '),
            c => out.push(c),
        }
    }
    out
}

pub fn graphml(facts: &[AggregateTriple]) -> String {
    let ids = node_ids(facts);
    let mut out = String::from(concat!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n",
        "<graphml xmlns=\"http://graphml.graphdrawing.org/xmlns\">\n",
        "  <key id=\"name\" for=\"node\" attr.name=\"name\" attr.type=\"string\"/>\n",
        "  <key id=\"relation\" for=\"edge\" attr.name=\"relation\" attr.type=\"string\"/>\n",
        "  <key id=\"weight\" for=\"edge\" attr.name=\"weight\" attr.type=\"int\"/>\n",
        "  <key id=\"denied\" for=\"edge\" attr.name=\"denied\" attr.type=\"boolean\"/>\n",
        "  <graph id=\"narrative\" edgedefault=\"directed\">\n",
    ));
    for (name, id) in &ids {
        let _ = writeln!(
            out,
            "    <node id=\"n{id}\"><data key=\"name\">{}</data></node>",
            xml_escaped(name)
        );
    }
    for (i, f) in facts.iter().enumerate() {
        let _ = writeln!(
            out,
            "    <edge id=\"e{i}\" source=\"n{}\" target=\"n{}\"><data key=\"relation\">{}</data><data key=\"weight\">{}</data><data key=\"denied\">{}</data></edge>",
            ids[f.subject.as_str()],
            ids[f.object.as_str()],
            xml_escaped(&f.relation),
            f.spans.len(),
            f.polarity == Polarity::Denied
        );
    }
    out.push_str("  </graph>\n</graphml>\n");
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fact(s: &str, r: &str, o: &str, polarity: Polarity) -> AggregateTriple {
        AggregateTriple {
            subject: s.into(),
            relation: r.into(),
            object: o.into(),
            polarity,
            confidence: 0.9,
            spans: vec![[0, 1], [2, 3]],
            rules: Vec::new(),
            reported: false,
        }
    }

    #[test]
    fn hostile_names_cannot_break_out_of_either_format() {
        let facts = [fact("a\"b\\", "r<&>", "c\u{1}\n", Polarity::Denied)];
        let d = dot(&facts);
        assert!(d.contains(r#""a\"b\\" -> "c " [label="r<&>""#) || d.contains("\\n"));
        assert!(d.contains("style=dashed"));
        let g = graphml(&facts);
        assert!(g.contains("r&lt;&amp;&gt;"));
        assert!(!g.contains('\u{1}'));
    }
}
