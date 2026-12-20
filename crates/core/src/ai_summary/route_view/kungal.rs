//! 将攻略的分段步骤投影到本地交互图。存档步骤是后续读档分支的真实起点。
use super::{Document, route_html};
use galgear_i18n::{Language, tr};
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};

fn localized<'a>(v: &'a Value, field: &str, lang: Language) -> Option<&'a str> {
    let locale = match lang {
        Language::Chinese => "zh-Hans",
        Language::Japanese => "ja",
        Language::English => "en",
    };
    let translations = match field {
        "condition" => "condition_localized",
        "remark" => "remark_localized",
        _ => "localized",
    };
    v[translations][locale]["value"]
        .as_str()
        .filter(|s| !s.is_empty())
        .or_else(|| v[field].as_str())
}

fn step_text(step: &Value, lang: Language) -> Option<String> {
    let mut line = localized(step, "step_text", lang)?.to_owned();
    if step["step_type"] == "heading" {
        line = format!("【{line}】");
    }
    if let Some(remark) = localized(step, "remark", lang) {
        line.push_str(&format!(" ({remark})"));
    }
    if step["is_achievement_only"] == true {
        line.push_str(&format!(" [{}]", tr(lang, "route.achievement")));
    }
    let alternatives: Vec<_> = step["alternatives"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|v| localized(v, "text", lang))
        .collect();
    if !alternatives.is_empty() {
        line.push_str(&format!(
            " ({} · {})",
            tr(lang, "route.alternatives"),
            alternatives.join(" / ")
        ));
    }
    Some(line)
}

fn node_id(kind: &str, key: &str) -> String {
    format!("{kind}_{key}")
}

fn reference(node: &Value) -> Option<String> {
    Some(node_id(
        node["node_type"].as_str()?,
        node["node_key"].as_str()?,
    ))
}

// 仅沿唯一入边回溯，合流或循环时停止，避免虚构通关顺序。
fn guides(nodes: &[Value], edges: &[Value]) -> Vec<Value> {
    let mut incoming = HashMap::<&str, Vec<usize>>::new();
    for (index, edge) in edges.iter().enumerate() {
        incoming
            .entry(edge["to"].as_str().unwrap_or_default())
            .or_default()
            .push(index);
    }
    let mut routes = Vec::new();
    for node in nodes
        .iter()
        .filter(|n| matches!(n["type"].as_str(), Some("ending" | "extra")))
    {
        let mut current = node["id"].as_str().unwrap_or_default();
        let mut path = vec![];
        let mut visited = std::collections::BTreeSet::new();
        while visited.insert(current) {
            let Some([index]) = incoming.get(current).map(Vec::as_slice) else {
                break;
            };
            path.push(*index);
            current = edges[*index]["from"].as_str().unwrap_or_default();
        }
        path.reverse();
        let choices: Vec<_> = path.iter().filter(|i| edges[**i]["label"] != "").collect();
        routes.push(json!({
            "name":node["title"], "entry":node["id"], "members":[node["id"]],
            "nodes":visited, "edges":path, "choices":choices, "guided":true
        }));
    }
    routes
}

pub(super) fn convert(source: Value, title: &str, lang: Language) -> Option<Document> {
    let chart = &source["chart"];
    let mut nodes = Vec::new();
    let mut edges = Vec::new();
    let mut labels = HashMap::new();
    for (field, kind, display, name) in [
        ("entry_points", "entry", "start", "label"),
        ("save_points", "save", "save", "label"),
        ("chart_endings", "ending", "ending", "ending_name"),
    ] {
        for item in chart[field].as_array()? {
            let id = node_id(kind, item["key"].as_str()?);
            let label = localized(item, name, lang)?;
            if labels.insert(id.clone(), label).is_some() {
                return None;
            }
            nodes.push(json!({"id":id,"title":label,"type":display}));
            if let Some(key) = item["unlocked_by_ending_key"].as_str() {
                edges
                    .push(json!({"from":node_id("ending",key),"to":id,"label":"","kind":"unlock"}));
            }
        }
    }
    let segments = chart["chart_segments"].as_array()?;
    if segments.is_empty() || segments.len() > 512 || nodes.len() > 512 {
        return None;
    }
    let sections: HashMap<_, _> = chart["route_sections"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|s| Some((s["key"].as_str()?, localized(s, "title", lang)?)))
        .collect();
    for (index, segment) in segments.iter().enumerate() {
        let mut from = reference(&segment["from_node"])?;
        let target = &segment["to_node"];
        let to = match target["node_type"].as_str()? {
            kind @ ("open" | "collect") => {
                let id = format!("stop_{index}");
                let key = if kind == "collect" {
                    "route.collect"
                } else {
                    "route.stop"
                };
                nodes.push(
                    json!({"id":id,"type":"extra","title":format!("{} · {}",tr(lang,key),index+1)}),
                );
                id
            }
            _ => reference(target)?,
        };
        let mut lines = Vec::new();
        if let Some(section) = segment["section_key"]
            .as_str()
            .and_then(|key| sections.get(key))
        {
            lines.push(format!("【{section}】"));
        }
        if let Some(condition) = localized(segment, "condition", lang) {
            lines.push(condition.to_owned());
        }
        for key in segment["requires_ending_keys"].as_array()?.iter() {
            let ending = labels.get(&node_id("ending", key.as_str()?))?;
            lines.push(format!("{} · {ending}", tr(lang, "route.requires")));
        }
        for step in segment["steps"].as_array()? {
            if step["step_type"] == "save" {
                let save = node_id("save", step["save_key"].as_str()?);
                edges.push(json!({"from":from,"to":save,"label":lines.join("\n")}));
                lines.clear();
                from = save;
            } else {
                lines.push(step_text(step, lang)?);
            }
        }
        edges.push(json!({"from":from,"to":to,"label":lines.join("\n")}));
    }
    let ids: HashSet<_> = nodes.iter().map(|n| &n["id"]).collect();
    if edges.len() > 512
        || edges
            .iter()
            .any(|e| !ids.contains(&e["from"]) || !ids.contains(&e["to"]))
    {
        return None;
    }
    let credit = ["source_site", "source_author", "source_page_url"]
        .iter()
        .filter_map(|k| source[*k].as_str())
        .collect::<Vec<_>>()
        .join(" · ");
    let notes: Vec<_> = chart["chart_legend"]
        .as_array()?
        .iter()
        .filter_map(|n| localized(n, "text", lang))
        .chain([credit.as_str()])
        .collect();
    let mut data = json!({
        "nodes":nodes, "edges":edges, "focus_routes":guides(&nodes,&edges),
        "validation":[], "uncertainties":notes
    });
    route_html::decorate(&mut data, title, lang);
    data["ui"]["review"] = json!(tr(lang, "route.kun_notes"));
    data["ui"]["entryChoices"] = json!(tr(lang, "route.kun_steps"));
    data["ui"]["draftNote"] = json!("KunGal");
    data["walkthrough"] = source;
    Some(Document::Interactive(data))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn save_splits_a_segment_and_reloads_share_the_prefix() {
        let mut source = json!({"chart":{
            "entry_points":[{"key":"start","label":"START"}],
            "save_points":[{"key":"s","label":"Save"}],
            "chart_endings":[{"key":"a","ending_name":"A"},{"key":"b","ending_name":"B"}],
            "chart_legend":[],
            "chart_segments":[
                {"from_node":{"node_type":"entry","node_key":"start"},"steps":[
                    {"step_type":"choice","step_text":"Yes","localized":{"zh-Hans":{"value":"是"}}},
                    {"step_type":"save","save_key":"s"},{"step_type":"action","step_text":"Run"}
                ],"requires_ending_keys":[],"to_node":{"node_type":"ending","node_key":"a"}},
                {"from_node":{"node_type":"save","node_key":"s"},"steps":[],"requires_ending_keys":["a"],
                 "to_node":{"node_type":"ending","node_key":"b"}}
            ]
        }});
        let Document::Interactive(data) =
            convert(source.clone(), "Test", Language::Chinese).unwrap()
        else {
            panic!()
        };
        assert_eq!(data["edges"][0]["label"], "是");
        assert_eq!(data["edges"][1]["from"], "save_s");
        assert_eq!(data["edges"][2]["label"], "前置结局 · A");
        assert_eq!(data["focus_routes"][1]["edges"], json!([0, 2]));
        assert_eq!(data["walkthrough"], source);
        source["chart"]["save_points"] = json!([]);
        assert!(convert(source, "Test", Language::English).is_none());
    }
}
