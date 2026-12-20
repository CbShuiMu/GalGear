//! Metadata providers share the existing local cache and Windows credential vault.
use crate::{
    credentials::{self, FanCredentials},
    providers::{self, Metadata, MetadataLink, Resource},
};
use galgear_i18n::Message;
use reqwest::{
    Url,
    blocking::{Client, RequestBuilder, Response},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    io::Read,
    path::Path,
    sync::Mutex,
    time::{Duration, Instant},
};

pub mod moyu;
mod erogamescape;
pub mod kungal;
mod nextmoe;
pub mod oauth;

/// 查询明确匹配的 NextMoe 游戏别名。已有 NextMoe 关联优先使用其 ID；
/// 无关联时仅接受唯一且名称相同的结果，避免误关联续作。未匹配返回空列表。
pub fn game_aliases(
    query: &str,
    associated_url: Option<&str>,
    credentials: &Credentials,
) -> Result<Vec<String>, Message> {
    let id = associated_url
        .and_then(|url| source_for_url(url).ok())
        .filter(|(source, _)| *source == "nextmoe")
        .map(|(_, id)| id);
    nextmoe::aliases(&providers::client()?, query, id.as_deref(), credentials)
}

pub const SOURCES: [&str; 6] = ["2dfan", "vndb", "erogamescape", "bangumi", "ymgal", "nextmoe"];

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Cover {
    pub title: String,
    pub url: String,
    pub image_url: String,
    pub thumbnail_url: String,
}

fn add_cover(covers: &mut Vec<Cover>, title: &str, url: &str, image: &Value) {
    let Some(image_url) = image["url"].as_str().filter(|url| !url.is_empty()) else {
        return;
    };
    if covers.iter().any(|cover| cover.image_url == image_url) {
        return;
    }
    covers.push(Cover {
        title: title.into(),
        url: url.into(),
        image_url: image_url.into(),
        thumbnail_url: image["thumbnail"]
            .as_str()
            .filter(|url| !url.is_empty())
            .unwrap_or(image_url)
            .into(),
    });
}

fn add_release_covers(covers: &mut Vec<Cover>, value: &Value, url: &str, vn_id: &str) {
    for release in value["results"].as_array().into_iter().flatten() {
        for image in release["images"].as_array().into_iter().flatten() {
            if matches!(image["type"].as_str(), Some("pkgfront" | "dig"))
                && image["vn"].as_str().is_none_or(|id| id == vn_id)
            {
                add_cover(covers, &text(release, "title"), url, image);
            }
        }
    }
}

/// Available front and digital covers for one associated work, without changing its metadata.
pub fn covers(domain: &str, url: &str, credentials: &Credentials) -> Result<Vec<Cover>, Message> {
    let (source, id) = source_for_url(url)?;
    if source == "nextmoe" {
        return nextmoe::covers(&providers::client()?, &id, url, credentials);
    }
    if source != "vndb" {
        let metadata = metadata(domain, url, credentials)?;
        let mut covers = Vec::new();
        if let Some(image_url) = metadata.cover_url {
            add_cover(
                &mut covers,
                &metadata.title,
                &metadata.url,
                &json!({"url":image_url}),
            );
        }
        return Ok(covers);
    }
    let client = providers::client()?;
    let vn_id = format!("v{id}");
    let value = request_json(auth(client.post("https://api.vndb.org/kana/vn"), source, credentials)
        .json(&json!({"filters":["id","=",vn_id],"fields":"title,image.url,image.thumbnail","results":1})))?;
    let mut covers = Vec::new();
    if let Some(vn) = value["results"].as_array().and_then(|rows| rows.first()) {
        add_cover(&mut covers, &text(vn, "title"), url, &vn["image"]);
    }
    // Release images include packaging backs and discs; offer only usable front covers.
    for page in 1..=3 {
        let value = request_json(auth(client.post("https://api.vndb.org/kana/release"), source, credentials)
            .json(&json!({"filters":["vn","=",["id","=",vn_id]],"fields":"title,images.url,images.thumbnail,images.type,images.vn","results":100,"page":page})))?;
        add_release_covers(&mut covers, &value, url, &vn_id);
        if value["more"] != true {
            break;
        }
    }
    Ok(covers)
}
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Credentials {
    /// 仅在内存中传递 2DFan 会话；仍由原凭据库条目保存，不能混入其他来源。
    #[serde(skip)]
    pub fan: Option<FanCredentials>,
    pub token: String,
    pub client_id: String,
    pub client_secret: String,
    /// 用户自备的 NextMoe 应用密钥，仅用于联邦补丁接口。
    pub patch_key: String,
    /// OAuth 轮换凭据，和其他密钥一起保存在系统凭据库。
    pub refresh_token: String,
    /// OAuth 访问令牌的 Unix 到期秒数；手动令牌为 0。
    pub expires_at: u64,
    /// 授权时使用的回调地址；旧凭据为空时沿用旧环回地址。
    pub oauth_redirect_uri: String,
    /// 内置 Bangumi 应用由服务端保管密钥，旧自建应用仍直接刷新。
    pub oauth_exchange: oauth::Exchange,
}
impl std::fmt::Debug for Credentials {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("DataSourceCredentials([redacted])")
    }
}
#[derive(Serialize)]
pub struct SourceStatus {
    pub source: String,
    pub configured: bool,
    /// 仅返回补丁密钥是否存在，不暴露密钥内容。
    pub patch_configured: bool,
}
pub fn validate_source(source: &str) -> Result<(), Message> {
    if SOURCES.contains(&source) {
        Ok(())
    } else {
        Err(Message::new("error.site_url"))
    }
}
pub fn credential_target(config: &Path, source: &str) -> Result<String, Message> {
    validate_source(source)?;
    if source == "2dfan" {
        return Ok(credentials::target(config));
    }
    #[cfg(windows)]
    let normalized = config.to_string_lossy().replace('/', "\\");
    #[cfg(windows)]
    let config = Path::new(&normalized);
    Ok(credentials::target(config).replace("/2DFan/", &format!("/{source}/")))
}
pub fn load(config: &Path, source: &str) -> Result<Credentials, Message> {
    let saved = credentials::load(&credential_target(config, source)?)?;
    decode_credentials(source, saved)
}
fn decode_credentials(source: &str, saved: FanCredentials) -> Result<Credentials, Message> {
    if source == "2dfan" {
        saved.validate()?;
        return Ok(Credentials {
            fan: Some(saved),
            ..Default::default()
        });
    }
    let mut value: Credentials = if saved.cookie.is_empty() {
        Credentials::default()
    } else {
        serde_json::from_str(&saved.cookie).map_err(|_| Message::new("auth.store_error"))?
    };
    value.token = saved.token;
    // 旧版应用密钥迁移到补丁字段，目录恢复匿名；绝不把用户令牌发给补丁接口。
    if source == "nextmoe" && value.token.starts_with("nmk_") {
        if value.patch_key.is_empty() {
            value.patch_key = std::mem::take(&mut value.token);
        } else {
            value.token.clear();
        }
    }
    Ok(value)
}

pub fn save(config: &Path, source: &str, value: &Credentials) -> Result<(), Message> {
    if source == "2dfan" {
        let fan = value.fan.as_ref().ok_or_else(|| Message::new("auth.invalid"))?;
        return credentials::save(&credential_target(config, source)?, fan);
    }
    let mut rest = value.clone();
    rest.token.clear();
    let saved = FanCredentials {
        token: value.token.clone(),
        cookie: serde_json::to_string(&rest).map_err(|_| Message::new("auth.store_error"))?,
        mode: "bearer".into(),
    };
    credentials::save(&credential_target(config, source)?, &saved)
}
pub fn statuses(config: &Path) -> Result<Vec<SourceStatus>, Message> {
    ["vndb", "erogamescape", "bangumi", "ymgal", "nextmoe"]
        .into_iter()
        .map(|source| {
            let value = if source == "erogamescape" { Credentials::default() } else { load(config, source)? };
            Ok(SourceStatus {
                source: source.into(),
                configured: !value.token.is_empty()
                    || (source == "ymgal" && !value.client_id.is_empty()),
                patch_configured: !value.patch_key.is_empty(),
            })
        })
        .collect()
}
fn api_error(detail: impl std::fmt::Display) -> Message {
    Message::detail("sources.api_error", detail)
}
fn response_json(response: Response) -> Result<Value, Message> {
    crate::rate_limit::check(&response)?;
    let status = response.status();
    if status.as_u16() == 401 || status.as_u16() == 403 {
        return Err(Message::new("sources.auth_error"));
    }
    if !status.is_success() {
        return Err(api_error(format!("HTTP {status}")));
    }
    let mut bytes = Vec::new();
    response
        .take(8 * 1024 * 1024 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| api_error("Response read failed"))?;
    if bytes.len() > 8 * 1024 * 1024 {
        return Err(api_error("Response too large"));
    }
    serde_json::from_slice(&bytes).map_err(|_| api_error("Invalid JSON response"))
}
fn request_json(request: RequestBuilder) -> Result<Value, Message> {
    response_json(request.send().map_err(|e| api_error(e.without_url()))?)
}
fn auth(request: RequestBuilder, source: &str, credentials: &Credentials) -> RequestBuilder {
    if credentials.token.is_empty() {
        request
    } else if source == "vndb" {
        request.header("Authorization", format!("Token {}", credentials.token))
    } else {
        request.bearer_auth(&credentials.token)
    }
}
struct YmToken {
    key: String,
    token: String,
    expires: Instant,
}
static YM_TOKEN: Mutex<Option<YmToken>> = Mutex::new(None);
fn ym_token(client: &Client, credentials: &Credentials) -> Result<String, Message> {
    let client_id = if credentials.client_id.is_empty() {
        "ymgal"
    } else {
        &credentials.client_id
    };
    let client_secret = if credentials.client_id.is_empty() {
        "luna0327"
    } else {
        &credentials.client_secret
    };
    let key = format!(
        "{:x}",
        Sha256::digest(format!("{client_id}\0{client_secret}"))
    );
    let mut cache = YM_TOKEN
        .lock()
        .map_err(|_| Message::new("error.operation"))?;
    if let Some(saved) = cache
        .as_ref()
        .filter(|saved| saved.key == key && saved.expires > Instant::now())
    {
        return Ok(saved.token.clone());
    }
    let value = request_json(client.get("https://www.ymgal.games/oauth/token").query(&[
        ("grant_type", "client_credentials"),
        ("client_id", client_id),
        ("client_secret", client_secret),
        ("scope", "public"),
    ]))?;
    let token = value["access_token"]
        .as_str()
        .filter(|token| !token.is_empty())
        .ok_or_else(|| Message::new("sources.auth_error"))?
        .to_owned();
    let seconds = value["expires_in"]
        .as_u64()
        .unwrap_or(3600)
        .saturating_sub(30);
    *cache = Some(YmToken {
        key,
        token: token.clone(),
        expires: Instant::now() + Duration::from_secs(seconds),
    });
    Ok(token)
}
fn ym_request(
    client: &Client,
    credentials: &Credentials,
    path: &str,
    query: &[(&str, &str)],
) -> Result<Value, Message> {
    for attempt in 0..2 {
        let token = ym_token(client, credentials)?;
        let response = client
            .get(format!("https://www.ymgal.games{path}"))
            .query(query)
            .header("Accept", "application/json;charset=utf-8")
            .header("version", "1")
            .bearer_auth(token)
            .send()
            .map_err(|e| api_error(e.without_url()))?;
        if response.status().as_u16() == 401 && attempt == 0 {
            *YM_TOKEN
                .lock()
                .map_err(|_| Message::new("error.operation"))? = None;
            continue;
        }
        let value = response_json(response)?;
        if value["success"] != true {
            return Err(api_error(format!("YMGal code {}", value["code"])));
        }
        return Ok(value["data"].clone());
    }
    Err(Message::new("sources.auth_error"))
}
pub fn check(source: &str, credentials: &Credentials) -> Result<(), Message> {
    validate_source(source)?;
    for text in [
        &credentials.token,
        &credentials.client_id,
        &credentials.client_secret,
    ] {
        if text.contains(['\r', '\n']) || text.len() > 1024 {
            return Err(Message::new("auth.invalid"));
        }
    }
    if source == "ymgal" && credentials.client_id.is_empty() != credentials.client_secret.is_empty()
    {
        return Err(Message::new("auth.invalid"));
    }
    let client = providers::client()?;
    match source {
        "vndb" if !credentials.token.is_empty() => {
            request_json(auth(
                client.get("https://api.vndb.org/kana/authinfo"),
                source,
                credentials,
            ))?;
        }
        "bangumi" if !credentials.token.is_empty() => {
            request_json(auth(
                client.get("https://api.bgm.tv/v0/me"),
                source,
                credentials,
            ))?;
        }
        "ymgal" => {
            ym_token(&client, credentials)?;
        }
        "nextmoe" => nextmoe::check(&client, credentials)?,
        _ => {}
    }
    Ok(())
}
fn text(value: &Value, key: &str) -> String {
    value[key].as_str().unwrap_or_default().to_owned()
}
fn preferred_title(value: &Value, original: &str, chinese: &str) -> String {
    let translated = text(value, chinese);
    if translated.is_empty() {
        text(value, original)
    } else {
        translated
    }
}
fn numeric_id(value: &Value) -> Option<String> {
    value.as_u64().map(|id| id.to_string()).or_else(|| {
        value
            .as_str()
            .filter(|id| !id.is_empty() && id.bytes().all(|c| c.is_ascii_digit()))
            .map(str::to_owned)
    })
}
pub fn source_for_url(url: &str) -> Result<(&'static str, String), Message> {
    let url = Url::parse(url).map_err(|_| Message::new("error.site_url"))?;
    if url.scheme() != "https"
        || !url.username().is_empty()
        || url.password().is_some()
        || url.port().is_some()
        || url.fragment().is_some()
    {
        return Err(Message::new("error.site_url"));
    }
    if matches!(url.host_str(), Some("erogamescape.dyndns.org" | "erogamescape.org")) {
        return erogamescape::url_id(&url).map(|id| ("erogamescape", id));
    }
    if url.query().is_some()
        && !(url.host_str() == Some("developer.nextmoe.dev") && url.query() == Some("nsfw=1"))
    {
        return Err(Message::new("error.site_url"));
    }
    let path = url.path().trim_end_matches('/');
    let (source, id) = match url.host_str() {
        Some("vndb.org") => ("vndb", path.strip_prefix("/v").map(str::to_owned)),
        Some("bgm.tv" | "bangumi.tv" | "chii.in") => {
            ("bangumi", path.strip_prefix("/subject/").map(str::to_owned))
        }
        Some("www.ymgal.games") => (
            "ymgal",
            path.to_ascii_lowercase()
                .strip_prefix("/ga")
                .map(str::to_owned),
        ),
        Some("api.nextmoe.dev") => (
            "nextmoe",
            path.strip_prefix("/v2/catalog/works/").map(str::to_owned),
        ),
        Some("developer.nextmoe.dev") => (
            "nextmoe",
            path.strip_prefix("/explore/work/").map(str::to_owned),
        ),
        _ if providers::is_fan_site(&url) => {
            ("2dfan", path.strip_prefix("/subjects/").map(str::to_owned))
        }
        _ => return Err(Message::new("error.site_url")),
    };
    let id = id
        .filter(|id| !id.is_empty() && id.bytes().all(|c| c.is_ascii_digit()))
        .ok_or_else(|| Message::new("error.site_url"))?;
    Ok((source, id.to_owned()))
}
pub fn search(
    source: &str,
    domain: &str,
    query: &str,
    credentials: &Credentials,
) -> Result<Vec<Resource>, Message> {
    search_with_client(&providers::client()?, source, domain, query, credentials)
}

/// 使用调用方持有的客户端查询资料，批量任务可复用连接池；鉴权仍逐次传入。
pub fn search_with_client(
    client: &Client,
    source: &str,
    domain: &str,
    query: &str,
    credentials: &Credentials,
) -> Result<Vec<Resource>, Message> {
    validate_source(source)?;
    let query = query.trim();
    if query.is_empty() || query.chars().count() > 95 {
        return Err(Message::new("error.metadata"));
    }
    if source == "2dfan" {
        return providers::search_fan(domain, query, credentials.fan.as_ref());
    }
    if source == "nextmoe" {
        return nextmoe::search(client, query, credentials);
    }
    if source == "erogamescape" {
        return erogamescape::search(client, query);
    }
    let value = match source {
        "vndb" => request_json(
            auth(
                client.post("https://api.vndb.org/kana/vn"),
                source,
                credentials,
            )
            .json(&json!({"filters":["search","=",query],"fields":"title,alttitle,aliases,titles.title,titles.latin,image.url,released,developers.name","results":20})),
        )?,
        "bangumi" => request_json(
            auth(
                client
                    .post("https://api.bgm.tv/v0/search/subjects")
                    .query(&[("limit", 20)]),
                source,
                credentials,
            )
            .json(&json!({"keyword":query,"filter":{"type":[4]},"sort":"match"})),
        )?,
        "ymgal" => ym_request(
            client,
            credentials,
            "/open/archive/search-game",
            &[
                ("mode", "list"),
                ("keyword", query),
                ("pageNum", "1"),
                ("pageSize", "20"),
            ],
        )?,
        _ => return Err(Message::new("error.site_url")),
    };
    let list = match source {
        "vndb" | "ymgal" => &value["results"],
        _ => &value["data"],
    };
    let list = if source == "ymgal" {
        &value["result"]
    } else {
        list
    };
    let entries = list
        .as_array()
        .ok_or_else(|| api_error("Missing search results"))?;
    entries
        .iter()
        .map(|entry| {
            let (title, url) = match source {
                "vndb" => {
                    let id = text(entry, "id");
                    if !id.starts_with('v') || !id[1..].bytes().all(|c| c.is_ascii_digit()) {
                        return Err(api_error("Invalid VNDB ID"));
                    }
                    (
                        preferred_title(entry, "title", "alttitle"),
                        format!("https://vndb.org/{id}"),
                    )
                }
                "bangumi" => (
                    preferred_title(entry, "name", "name_cn"),
                    format!(
                        "https://bgm.tv/subject/{}",
                        numeric_id(&entry["id"]).ok_or_else(|| api_error("Invalid subject ID"))?
                    ),
                ),
                _ => (
                    preferred_title(entry, "name", "chineseName"),
                    format!(
                        "https://www.ymgal.games/ga{}",
                        numeric_id(&entry["id"]).ok_or_else(|| api_error("Invalid archive ID"))?
                    ),
                ),
            };
            Ok(Resource {
                aliases: search_names(source, entry),
                cover_url: entry["image"]["url"].as_str().or_else(|| entry["images"]["common"].as_str()).map(str::to_owned),
                brand: join_names(&entry["developers"]),
                release_date: entry["released"].as_str().or_else(|| entry["date"].as_str()).unwrap_or_default().into(),
                title,
                url,
                source: source.into(),
                ..Default::default()
            })
        })
        .collect()
}
fn search_names(source: &str, entry: &Value) -> Vec<String> {
    let fields = match source {
        "vndb" => ["title", "alttitle"],
        "bangumi" => ["name", "name_cn"],
        _ => ["name", "chineseName"],
    };
    let mut names: Vec<_> = fields.iter().map(|field| text(entry, field)).collect();
    if source == "vndb" {
        names.extend(
            entry["aliases"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|name| name.as_str().map(str::to_owned)),
        );
        for title in entry["titles"].as_array().into_iter().flatten() {
            names.push(text(title, "title"));
            names.push(text(title, "latin"));
        }
    }
    galgear_tags::normalize(names)
}

fn join_names(value: &Value) -> String {
    value
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|item| item["name"].as_str())
        .collect::<Vec<_>>()
        .join("、")
}
fn add_credit(meta: &mut Metadata, role: &str, name: &str, url: &str) {
    let role = role.to_lowercase();
    let field = if role.contains("原画")
        || role.contains("角色设计")
        || role.contains("キャラクター")
        || ["art", "chardesign"].contains(&role.as_str())
    {
        "artists"
    } else if role.contains("剧本")
        || role.contains("脚本")
        || role.contains("シナリオ")
        || role == "scenario"
    {
        "writers"
    } else if role.contains("音乐")
        || role.contains("音楽")
        || role.contains("作曲")
        || role == "music"
    {
        "music"
    } else if role.contains("歌") || role == "songs" {
        "singers"
    } else if role.contains("声优") || role.contains("声優") || role.contains("配音") {
        "voices"
    } else if role.contains("开发") || role.contains("开发商") || role.contains("游戏开发商")
    {
        "developer"
    } else if role.contains("发行") {
        "publisher"
    } else {
        return;
    };
    let mut names = meta.field(field).unwrap_or_default().to_owned();
    if names.split('、').any(|existing| existing == name) || name.is_empty() {
        return;
    }
    if !names.is_empty() {
        names.push('、');
    }
    names.push_str(name);
    let links = std::mem::take(&mut meta.links);
    meta.set_field(field, &names);
    meta.links = links;
    if !url.is_empty() {
        meta.links.push(MetadataLink {
            field: field.into(),
            name: name.into(),
            url: url.into(),
        });
    }
}
pub fn parse_vndb(value: &Value, url: &str) -> Result<Metadata, Message> {
    let vn = value["results"]
        .as_array()
        .and_then(|entries| entries.first())
        .ok_or_else(|| Message::new("error.metadata"))?;
    let mut meta = Metadata {
        url: url.into(),
        title: preferred_title(vn, "title", "alttitle"),
        description: text(vn, "description"),
        release_date: text(vn, "released"),
        developer: join_names(&vn["developers"]),
        cover_url: vn["image"]["url"].as_str().map(str::to_owned),
        schema_version: providers::METADATA_SCHEMA_VERSION,
        ..Default::default()
    };
    meta.brand.clone_from(&meta.developer);
    meta.tags = vn["tags"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|tag| tag["spoiler"].as_u64().unwrap_or(0) == 0)
        .filter_map(|tag| tag["name"].as_str().map(str::to_owned))
        .collect();
    for staff in vn["staff"].as_array().into_iter().flatten() {
        add_credit(
            &mut meta,
            &text(staff, "role"),
            &text(staff, "name"),
            &format!("https://vndb.org/{}", text(staff, "id")),
        );
    }
    Ok(meta)
}
fn infobox_value(value: &Value) -> String {
    if let Some(text) = value.as_str() {
        text.into()
    } else {
        value
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|item| item["v"].as_str())
            .collect::<Vec<_>>()
            .join("、")
    }
}
pub fn parse_bangumi(value: &Value, url: &str) -> Result<Metadata, Message> {
    if value["type"].as_u64() != Some(4) {
        return Err(Message::new("error.metadata"));
    }
    let mut meta = Metadata {
        url: url.into(),
        title: preferred_title(value, "name", "name_cn"),
        description: text(value, "summary"),
        release_date: text(value, "date"),
        cover_url: value["images"]["large"].as_str().map(str::to_owned),
        schema_version: providers::METADATA_SCHEMA_VERSION,
        ..Default::default()
    };
    meta.tags = value["tags"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|item| item["name"].as_str().map(str::to_owned))
        .collect();
    for item in value["infobox"].as_array().into_iter().flatten() {
        add_credit(
            &mut meta,
            &text(item, "key"),
            &infobox_value(&item["value"]),
            "",
        );
    }
    meta.brand.clone_from(&meta.developer);
    Ok(meta)
}
pub fn parse_ymgal(value: &Value, url: &str) -> Result<Metadata, Message> {
    let game = &value["game"];
    if game["gid"].is_null() {
        return Err(Message::new("error.metadata"));
    }
    let mut meta = Metadata {
        url: url.into(),
        title: preferred_title(game, "name", "chineseName"),
        description: text(game, "introduction"),
        release_date: text(game, "releaseDate"),
        cover_url: game["mainImg"].as_str().map(str::to_owned),
        schema_version: providers::METADATA_SCHEMA_VERSION,
        ..Default::default()
    };
    for staff in game["staff"].as_array().into_iter().flatten() {
        let link = numeric_id(&staff["pid"])
            .map(|id| format!("https://www.ymgal.games/pa{id}"))
            .unwrap_or_default();
        add_credit(
            &mut meta,
            &text(staff, "job_name"),
            &text(staff, "emp_name"),
            &link,
        );
    }
    for character in game["characters"].as_array().into_iter().flatten() {
        if let Some(id) = numeric_id(&character["cvId"]) {
            add_credit(
                &mut meta,
                "声优",
                &text(&value["pidMapping"][&id], "name"),
                &format!("https://www.ymgal.games/pa{id}"),
            );
        }
    }
    Ok(meta)
}
fn add_bangumi_people(meta: &mut Metadata, people: &Value) {
    for person in people.as_array().into_iter().flatten() {
        add_credit(
            meta,
            &text(person, "relation"),
            &text(person, "name"),
            &format!("https://bgm.tv/person/{}", person["id"]),
        );
    }
}

pub fn metadata(domain: &str, url: &str, credentials: &Credentials) -> Result<Metadata, Message> {
    metadata_with_client(&providers::client()?, domain, url, credentials)
}

/// 使用调用方连接池读取完整资料，不缓存账号凭据。
pub fn metadata_with_client(
    client: &Client,
    domain: &str,
    url: &str,
    credentials: &Credentials,
) -> Result<Metadata, Message> {
    let (source, id) = source_for_url(url)?;
    if source == "2dfan" {
        return providers::fan_metadata(domain, url, credentials.fan.as_ref());
    }
    match source {
        "erogamescape" => erogamescape::metadata(client, &id),
        "vndb" => {
            let value = request_json(auth(client.post("https://api.vndb.org/kana/vn"),source,credentials).json(&json!({"filters":["id","=",format!("v{id}")],"fields":"title,alttitle,description,released,image.url,developers.name,tags.name,tags.spoiler,staff.name,staff.role","results":1})))?;
            parse_vndb(&value, url)
        }
        "bangumi" => {
            let value = request_json(auth(
                client.get(format!("https://api.bgm.tv/v0/subjects/{id}")),
                source,
                credentials,
            ))?;
            let mut meta = parse_bangumi(&value, url)?;
            let people = request_json(auth(
                client.get(format!("https://api.bgm.tv/v0/subjects/{id}/persons")),
                source,
                credentials,
            ))?;
            add_bangumi_people(&mut meta, &people);
            Ok(meta)
        }
        "ymgal" => {
            let value = ym_request(client, credentials, "/open/archive", &[("gid", &id)])?;
            let mut meta = parse_ymgal(&value, url)?;
            if let Some(org_id) = numeric_id(&value["game"]["developerId"]).filter(|id| id != "0") {
                let org = ym_request(client, credentials, "/open/archive", &[("orgId", &org_id)])?;
                meta.developer = text(&org["org"], "name");
                meta.brand.clone_from(&meta.developer);
                if !meta.brand.is_empty() {
                    meta.links.push(MetadataLink {
                        field: "brand".into(),
                        name: meta.brand.clone(),
                        url: format!("https://www.ymgal.games/oa{org_id}"),
                    });
                }
            }
            Ok(meta)
        }
        "nextmoe" => nextmoe::metadata(client, &id, url, credentials),
        _ => Err(Message::new("error.site_url")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fan_credentials_are_forwarded_without_decoding_cookie_as_json_or_serializing_secrets() {
        let config = Path::new("C:/Fixture/settings.json");
        assert_eq!(
            credential_target(config, "2dfan").unwrap(),
            credentials::target(config)
        );
        let saved = FanCredentials {
            mode: "csrf".into(),
            token: "fixture-token".into(),
            cookie: "session=fixture-session".into(),
        };
        let credentials = decode_credentials("2dfan", saved.clone()).unwrap();
        assert_eq!(credentials.fan.as_ref(), Some(&saved));
        assert!(credentials.token.is_empty());
        let serialized = serde_json::to_string(&credentials).unwrap();
        assert!(!serialized.contains("fixture-"));
        assert!(!format!("{credentials:?}").contains("fixture-"));
    }

    #[cfg(windows)]
    #[test]
    fn fan_queries_load_the_existing_windows_credential_entry() {
        let directory = tempfile::tempdir().unwrap();
        let config = directory.path().join("settings.json");
        let target = credentials::target(&config);
        let saved = FanCredentials {
            mode: "bearer".into(),
            token: "fixture-token".into(),
            cookie: "session=fixture-session".into(),
        };
        // 使用临时路径生成独立凭据键，绝不读取或修改用户的账号条目。
        credentials::save(&target, &saved).unwrap();
        let loaded = load(&config, "2dfan");
        credentials::clear(&target).unwrap();
        assert_eq!(loaded.unwrap().fan, Some(saved));
    }

    #[test]
    fn search_names_preserve_original_translated_and_alternate_titles() {
        let value = json!({"title":"Latin", "alttitle":"原名", "aliases":["別名"],
            "titles":[{"title":"中文译名", "latin":null}]});
        assert_eq!(
            search_names("vndb", &value),
            ["Latin", "原名", "別名", "中文译名"]
        );
        assert_eq!(
            search_names("bangumi", &json!({"name":"原名", "name_cn":"译名"})),
            ["原名", "译名"]
        );
        assert_eq!(
            search_names("ymgal", &json!({"name":"原名", "chineseName":"译名"})),
            ["原名", "译名"]
        );
    }

    #[test]
    fn fan_search_metadata_and_cover_queries_all_use_supplied_credentials() {
        let credentials = Credentials {
            fan: Some(FanCredentials {
                mode: "csrf".into(),
                cookie: "invalid-cookie".into(),
                ..Default::default()
            }),
            ..Default::default()
        };
        // 无效凭据应在本机校验失败；若任何入口退回匿名，就会错误地发出网络请求。
        assert_eq!(
            search("2dfan", "https://2dfmax.top", "fixture", &credentials)
                .unwrap_err()
                .key,
            "auth.invalid"
        );
        assert_eq!(
            metadata(
                providers::DEFAULT_FAN_DOMAIN,
                "https://2dfan.top/subjects/1",
                &credentials
            )
            .unwrap_err()
            .key,
            "auth.invalid"
        );
        assert_eq!(
            covers(
                providers::DEFAULT_FAN_DOMAIN,
                "https://2dfmax.top/subjects/1",
                &credentials
            )
            .unwrap_err()
            .key,
            "auth.invalid"
        );
    }
    #[test]
    fn release_covers_deduplicate_images_and_exclude_backs_and_other_bundle_games() {
        let value = json!({"results":[{"title":"Release", "images":[
            {"url":"front.jpg","thumbnail":"thumb.jpg","type":"pkgfront","vn":null},
            {"url":"front.jpg","type":"dig","vn":"v17"},
            {"url":"back.jpg","type":"pkgback","vn":null},
            {"url":"other.jpg","type":"pkgfront","vn":"v18"},
            {"url":"digital.jpg","type":"dig","vn":"v17"}
        ]}]});
        let mut covers = Vec::new();
        add_release_covers(&mut covers, &value, "https://vndb.org/v17", "v17");
        assert_eq!(
            covers
                .iter()
                .map(|cover| (cover.image_url.as_str(), cover.thumbnail_url.as_str()))
                .collect::<Vec<_>>(),
            vec![("front.jpg", "thumb.jpg"), ("digital.jpg", "digital.jpg")]
        );
    }

    #[test]
    fn provider_urls_reject_confusable_hosts_paths_and_credentials() {
        for url in [
            "https://vndb.org.evil.test/v1",
            "https://vndb.org/v1/other",
            "https://bgm.tv/subject/no",
            "https://user@www.ymgal.games/ga1",
        ] {
            assert!(source_for_url(url).is_err());
        }
        assert_eq!(
            source_for_url("https://www.ymgal.games/GA31147").unwrap(),
            ("ymgal", "31147".into())
        );
    }
    #[test]
    fn nextmoe_work_urls_accept_only_catalog_paths_and_the_nsfw_switch() {
        assert_eq!(
            source_for_url("https://developer.nextmoe.dev/explore/work/15?nsfw=1").unwrap(),
            ("nextmoe", "15".into())
        );
        assert_eq!(
            source_for_url("https://developer.nextmoe.dev/explore/work/15").unwrap(),
            ("nextmoe", "15".into())
        );
        for url in [
            "https://developer.nextmoe.dev/explore/work/15?nsfw=1&other=1",
            "https://developer.nextmoe.dev/explore/work/15?nsfw=true",
            "https://developer.nextmoe.dev/explore/work/15/other",
            "https://developer.nextmoe.dev/explore/work/not-a-number",
            "https://user@developer.nextmoe.dev/explore/work/15?nsfw=1",
            "https://api.nextmoe.dev/v2/catalog/works/15?nsfw=1",
        ] {
            assert!(source_for_url(url).is_err(), "accepted {url}");
        }
    }
    #[test]
    fn source_metadata_preserves_story_credits_and_cover() {
        let value = json!({"type":4,"name":"Game","summary":"First\n\nSecond","images":{"large":"https://lain.bgm.tv/cover.jpg"},"infobox":[{"key":"开发","value":"Brand"},{"key":"原画","value":[{"v":"Artist"}]}]});
        let meta = parse_bangumi(&value, "https://bgm.tv/subject/1").unwrap();
        assert_eq!(meta.brand, "Brand");
        assert_eq!(meta.artists, "Artist");
        assert_eq!(meta.description, "First\n\nSecond");
        assert!(meta.cover_url.is_some());
    }
    #[test]
    fn ymgal_maps_staff_and_character_voice_actors() {
        let value = json!({"game":{"gid":"1","name":"Game","staff":[{"emp_name":"Writer","job_name":"剧本","pid":"8"}],"characters":[{"cvId":"9"}]},"pidMapping":{"9":{"name":"Voice"}}});
        let meta = parse_ymgal(&value, "https://www.ymgal.games/ga1").unwrap();
        assert_eq!(meta.writers, "Writer");
        assert_eq!(meta.voices, "Voice");
    }
    #[test]
    fn staff_and_companies_are_kept_out_of_imported_tags() {
        let value = json!({"results":[{"title":"Game","developers":[{"name":"Studio"}],"tags":[{"name":"ADV","spoiler":0}],"staff":[{"name":"Director","role":"director"},{"name":"Alice Smith","role":"scenario"}]}]});
        let meta = parse_vndb(&value, "https://vndb.org/v1").unwrap();
        assert_eq!(meta.tags, ["ADV"]);
        assert_eq!(meta.tag_names(), ["ADV"]);
        assert_eq!(meta.writers, "Alice Smith");
        assert_eq!(meta.developer, "Studio");
        let value = json!({"game":{"gid":"1","name":"Game","staff":[{"emp_name":"Producer","job_name":"制作总指挥"}]}});
        let meta = parse_ymgal(&value, "https://www.ymgal.games/ga1").unwrap();
        assert!(meta.tag_names().is_empty());
    }

    #[test]
    fn bangumi_related_people_keep_credits_and_links_without_becoming_tags() {
        let value = json!({"type":4,"name":"Game","tags":[{"name":"ADV"}],
            "infobox":[{"key":"开发","value":"Studio"}]});
        let mut meta = parse_bangumi(&value, "https://bgm.tv/subject/1").unwrap();
        add_bangumi_people(
            &mut meta,
            &json!([
                {"id":2,"name":"Writer","relation":"剧本"},
                {"id":3,"name":"Voice","relation":"声优"},
                {"id":4,"name":"Director","relation":"监督"}
            ]),
        );
        assert_eq!(meta.tag_names(), ["ADV"]);
        assert_eq!(
            (meta.writers.as_str(), meta.voices.as_str()),
            ("Writer", "Voice")
        );
        assert_eq!(meta.brand, "Studio");
        assert!(
            meta.links
                .iter()
                .any(|link| link.name == "Voice" && link.url == "https://bgm.tv/person/3")
        );
    }
}

#[cfg(test)]
mod credential_migration_tests {
    use super::*;
    #[test]
    fn legacy_application_key_moves_to_patch_access_without_losing_user_tokens() {
        for cookie in ["", "{}"] {
            let migrated = decode_credentials(
                "nextmoe",
                FanCredentials {
                    token: "nmk_test_fixture".into(),
                    cookie: cookie.into(),
                    mode: "bearer".into(),
                },
            )
            .unwrap();
            assert!(migrated.token.is_empty());
            assert_eq!(migrated.patch_key, "nmk_test_fixture");
        }
        let value = decode_credentials(
            "nextmoe",
            FanCredentials {
                token: "user-token".into(),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(value.token, "user-token");
        assert!(value.patch_key.is_empty());
    }
}
