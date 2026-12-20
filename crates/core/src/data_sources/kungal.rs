//! KunGal 与 NextMoe 共用作品编号。仅按公开资料匹配，不发送目录或游戏文件。
use super::{Credentials, api_error, nextmoe, request_json, source_for_url};
use crate::providers::{Metadata, client};
use galgear_i18n::Message;
use serde::{Deserialize, Serialize};
use serde_json::Value;

const API: &str = "https://www.kungal.com/api/v1/walkthroughs";

/// 列表中查到的作品和攻略编号，详情返回时再次核对。
#[derive(Clone, Copy, Serialize, Deserialize)]
pub struct Walkthrough {
    work: u64,
    pub id: u64,
}

fn number(value: &Value) -> Option<u64> {
    value.as_str()?.parse().ok().filter(|id| *id > 0)
}

fn select(list: &Value, work: u64) -> Result<Option<Walkthrough>, Message> {
    let invalid = || api_error("Invalid KunGal walkthrough list");
    if list["object"] != "list" {
        return Err(invalid());
    }
    for item in list["items"].as_array().ok_or_else(invalid)? {
        if number(&item["work_id"]) != Some(work) || item["object"] != "walkthrough" {
            return Err(invalid());
        }
        if item["segment_count"].as_u64().ok_or_else(invalid)? > 0 {
            return Ok(Some(Walkthrough {
                work,
                id: number(&item["id"]).ok_or_else(invalid)?,
            }));
        }
    }
    Ok(None)
}

/// 优先使用已关联的 NextMoe 编号，其他资料仅接受唯一精确匹配。
pub fn lookup(meta: &Metadata) -> Result<Option<Walkthrough>, Message> {
    let client = client()?;
    let id = match source_for_url(&meta.url) {
        Ok(("nextmoe", id)) => id,
        _ if !meta.title.trim().is_empty() => {
            let Some(id) =
                nextmoe::matched_id(&client, meta.title.trim(), &Credentials::default())?
            else {
                return Ok(None);
            };
            id
        }
        _ => return Ok(None),
    };
    let work = id.parse().map_err(|_| api_error("Invalid NextMoe ID"))?;
    let list = request_json(
        client
            .get(API)
            .query(&[("work_id", id.as_str()), ("include_nsfw", "true")]),
    )?;
    select(&list, work)
}

/// 点击后再取完整攻略。固定请求目标，不访问攻略中的第三方链接。
pub fn fetch(key: Walkthrough) -> Result<Value, Message> {
    let value = request_json(client()?.get(format!("{API}/{}", key.id)))?;
    if value["object"] != "walkthrough"
        || number(&value["id"]) != Some(key.id)
        || number(&value["work_id"]) != Some(key.work)
    {
        return Err(Message::new("route.kun_invalid"));
    }
    Ok(value)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn only_accept_nonempty_matching_walkthroughs() {
        let mut list = json!({"object":"list","items":[]});
        assert!(select(&list, 15).unwrap().is_none());
        list["items"] =
            json!([{"object":"walkthrough","work_id":"15","id":"2804","segment_count":15}]);
        assert_eq!(select(&list, 15).unwrap().unwrap().id, 2804);
        assert!(select(&list, 16).is_err());
        list["items"][0]["segment_count"] = json!(0);
        assert!(select(&list, 15).unwrap().is_none());
        assert!(select(&Value::Null, 15).is_err());
    }
}
