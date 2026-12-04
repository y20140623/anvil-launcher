//! 微软账号登录链路：
//! 设备码 OAuth（微软）→ Xbox Live → XSTS → Minecraft 服务 → 玩家档案。
//! 全程同步，HTTP 复用现有 ureq 连接池；不保存密码，只走官方页面授权。

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::sync::OnceLock;

const DEVICE_CODE_URL: &str = "https://login.microsoftonline.com/consumers/oauth2/v2.0/devicecode";
const TOKEN_URL: &str = "https://login.microsoftonline.com/common/oauth2/v2.0/token";
const XBL_URL: &str = "https://user.auth.xboxlive.com/user/authenticate";
const XSTS_URL: &str = "https://xsts.auth.xboxlive.com/xsts/authorize";
const MC_AUTH_URL: &str = "https://api.minecraftservices.com/authentication/login_with_xbox";
const MC_PROFILE_URL: &str = "https://api.minecraftservices.com/minecraft/profile";

fn agent() -> ureq::Agent {
    static AGENT: OnceLock<ureq::Agent> = OnceLock::new();
    AGENT
        .get_or_init(|| {
            ureq::AgentBuilder::new()
                .timeout_connect(std::time::Duration::from_secs(12))
                .timeout_read(std::time::Duration::from_secs(30))
                .user_agent("AnvilLauncher/0.1")
                .build()
        })
        .clone()
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct SavedAccount {
    /// "microsoft" / "offline"
    pub kind: String,
    pub username: String,
    /// 带短横线的 UUID
    pub uuid: String,
    pub mc_token: String,
    pub mc_expires_at: u64,
    pub refresh_token: String,
    pub ms_access: String,
    pub xuid: String,
}

#[derive(Debug, Clone)]
pub struct DeviceFlow {
    pub device_code: String,
    pub user_code: String,
    pub verification_uri: String,
    pub expires_in: u64,
    pub interval: u64,
}

#[derive(Debug, Clone)]
pub struct MsToken {
    pub access_token: String,
    pub refresh_token: String,
    pub expires_in: u64,
}

#[derive(Debug, Clone)]
pub struct XblResult {
    pub token: String,
    pub uhs: String,
    pub xuid: String,
}

/// 从 claims 数组里取第一个字符串值：元素可能是裸字符串，也可能是对象（按 key 取值）
fn first_claim(arr: &Value, key: &str) -> Option<String> {
    arr.as_array()?.first().and_then(|el| {
        el.as_str()
            .map(|s| s.to_string())
            .or_else(|| el.get(key).and_then(|x| x.as_str()).map(|s| s.to_string()))
    })
}

fn err_body(status: u16, raw: &str) -> String {    let v: Value = serde_json::from_str(raw).unwrap_or(Value::Null);
    let msg = v
        .get("errorMessage")
        .and_then(|v| v.as_str())
        .or_else(|| v.get("error_description").and_then(|v| v.as_str()))
        .or_else(|| v.get("error").and_then(|v| v.as_str()))
        .unwrap_or("");
    let msg = if msg.is_empty() {
        raw.trim().chars().take(200).collect::<String>()
    } else {
        msg.to_string()
    };
    format!("HTTP {}: {}", status, msg)
}

/// 1. 申请设备码
pub fn start_device_flow(client_id: &str) -> Result<DeviceFlow, String> {
    if client_id.trim().is_empty() {
        return Err(crate::i18n::t("未配置 Microsoft 客户端 ID（设置 → 高级 → Microsoft 客户端 ID）", "Microsoft client ID not configured (Settings → Advanced → Microsoft client ID)").into());
    }
    let resp = agent()
        .post(DEVICE_CODE_URL)
        .send_form(&[
            ("client_id", client_id),
            ("scope", "XboxLive.signin offline_access"),
        ]);
    let resp = match resp {
        Ok(r) => r,
        Err(ureq::Error::Status(code, r)) => {
            let raw = r.into_string().unwrap_or_default();
            let body: Value = serde_json::from_str(&raw).unwrap_or(Value::Null);
            let msg = body
                .get("error_description")
                .and_then(|x| x.as_str())
                .or_else(|| body.get("error").and_then(|x| x.as_str()))
                .unwrap_or("未知原因");
            // 只保留 AADSTS 那段的简短说明，避免把整段长文本塞给用户
            let brief = msg
                .split("Trace ID:")
                .next()
                .unwrap_or(msg)
                .trim()
                .to_string();
            if code == 400 {
                return Err(crate::i18n::tf(format!("客户端 ID 无效或未获授权：{}", brief), format!("Invalid or unauthorized client ID: {}", brief)));
            }
            return Err(err_body(code, &raw));
        }
        Err(e) => return Err(crate::i18n::tf(format!("申请设备码失败（网络）：{}", e), format!("Failed to request device code (network): {}", e))),
    };
    let v: Value = resp
        .into_json()
        .map_err(|e| crate::i18n::tf(format!("设备码响应解析失败: {}", e), format!("Failed to parse device-code response: {}", e)))?;
    Ok(DeviceFlow {
        device_code: v
            .get("device_code")
            .and_then(|x| x.as_str())
            .ok_or(crate::i18n::t("缺少 device_code", "Missing device_code"))?
            .to_string(),
        user_code: v
            .get("user_code")
            .and_then(|x| x.as_str())
            .ok_or(crate::i18n::t("缺少 user_code", "Missing user_code"))?
            .to_string(),
        verification_uri: v
            .get("verification_uri")
            .and_then(|x| x.as_str())
            .unwrap_or("https://www.microsoft.com/link")
            .to_string(),
        expires_in: v.get("expires_in").and_then(|x| x.as_u64()).unwrap_or(900),
        interval: v.get("interval").and_then(|x| x.as_u64()).unwrap_or(5),
    })
}

pub enum Poll {
    Pending,
    Authorized(MsToken),
}

/// 2. 轮询微软令牌（未授权返回 Pending，已授权返回令牌）
pub fn poll_token(client_id: &str, device_code: &str) -> Result<Poll, String> {
    let resp = agent()
        .post(TOKEN_URL)
        .send_form(&[
            ("client_id", client_id),
            ("grant_type", "urn:ietf:params:oauth:grant-type:device_code"),
            ("device_code", device_code),
        ]);
    match resp {
        Ok(r) => {
            let v: Value = r.into_json().map_err(|e| crate::i18n::tf(format!("令牌响应解析失败: {}", e), format!("Failed to parse token response: {}", e)))?;
            let access = v.get("access_token").and_then(|x| x.as_str());
            match access {
                Some(a) => Ok(Poll::Authorized(MsToken {
                    access_token: a.to_string(),
                    refresh_token: v
                        .get("refresh_token")
                        .and_then(|x| x.as_str())
                        .unwrap_or("")
                        .to_string(),
                    expires_in: v.get("expires_in").and_then(|x| x.as_u64()).unwrap_or(3600),
                })),
                None => {
                    let err = v.get("error").and_then(|x| x.as_str()).unwrap_or("");
                    match err {
                        "authorization_pending" | "slow_down" => Ok(Poll::Pending),
                        "authorization_declined" => Err(crate::i18n::t("授权被拒绝", "Authorization declined").into()),
                        "expired_token" | "bad_verification_code" => Err(crate::i18n::t("设备码已过期，请重新发起登录", "The device code expired, please start sign-in again").into()),
                        other => Err(crate::i18n::tf(format!("登录未完成: {}", other), format!("Sign-in not completed: {}", other))),
                    }
                }
            }
        }
        Err(ureq::Error::Status(code, r)) => {
            let raw = r.into_string().unwrap_or_default();
            let body: Value = serde_json::from_str(&raw).unwrap_or(Value::Null);
            let err = body.get("error").and_then(|x| x.as_str()).unwrap_or("");
            match err {
                "authorization_pending" | "slow_down" => Ok(Poll::Pending),
                "authorization_declined" => Err(crate::i18n::t("授权被拒绝", "Authorization declined").into()),
                "expired_token" | "bad_verification_code" => Err(crate::i18n::t("设备码已过期，请重新发起登录", "The device code expired, please start sign-in again").into()),
                _ => Err(err_body(code, &raw)),
            }
        }
        Err(e) => Err(crate::i18n::tf(format!("轮询令牌失败: {}", e), format!("Token polling failed: {}", e))),
    }
}

/// 3. 微软令牌换 Xbox Live 用户令牌
pub fn xbl_authenticate(ms_access: &str) -> Result<XblResult, String> {
    let body = json!({
        "Properties": {
            "AuthMethod": "RPS",
            "SiteName": "user.auth.xboxlive.com",
            // RPS 票据需要 d= 前缀，这是 Xbox Live 的标准格式
            "RpsTicket": format!("d={}", ms_access),
        },
        "RelyingParty": "http://auth.xboxlive.com",
        "TokenType": "JWT",
    });
    let resp = agent()
        .post(XBL_URL)
        .set("Content-Type", "application/json")
        .send_json(body);
    let resp = match resp {
        Ok(r) => r,
        Err(ureq::Error::Status(code, r)) => {
            let raw = r.into_string().unwrap_or_default();
            return Err(err_body(code, &raw));
        }
        Err(e) => return Err(crate::i18n::tf(format!("网络错误: {}", e), format!("Network error: {}", e))),
    };
    let v: Value = resp.into_json().map_err(|e| crate::i18n::tf(format!("XBL 响应解析失败: {}", e), format!("Failed to parse XBL response: {}", e)))?;
    let token = v.get("Token").and_then(|x| x.as_str()).ok_or(crate::i18n::t("XBL 缺少 Token", "XBL response is missing Token"))?;
    let claims = v.get("DisplayClaims").cloned().unwrap_or(Value::Null);
    // 兼容两种 DisplayClaims 布局：
    // 旧：uhs:[{"u":"..."}]、xuid:[{"xuid":"..."}]；新：xui:[{"uhs":"...","xid":"..."}]
    let uhs = claims
        .get("uhs")
        .and_then(|x| first_claim(x, "u"))
        .or_else(|| claims.get("xui").and_then(|x| first_claim(x, "uhs")))
        .or_else(|| claims.get("xui").and_then(|x| first_claim(x, "u")))
        .unwrap_or_default();
    let xuid = claims
        .get("xuid")
        .and_then(|x| first_claim(x, "xuid"))
        .or_else(|| claims.get("xui").and_then(|x| first_claim(x, "xid")))
        .or_else(|| claims.get("xui").and_then(|x| first_claim(x, "xuid")))
        .unwrap_or_default();
    if uhs.is_empty() {
        return Err(crate::i18n::t("XBL 响应缺少用户标识（uhs），无法继续登录", "XBL response is missing the user hash (uhs), cannot continue").into());
    }
    Ok(XblResult { token: token.to_string(), uhs, xuid })
}

/// 4. 换取 Minecraft 用的 XSTS 令牌
pub fn xsts_authorize(xbl_token: &str) -> Result<String, String> {
    let body = json!({
        "Properties": { "SandboxId": "RETAIL", "UserTokens": [xbl_token] },
        "RelyingParty": "rp://api.minecraftservices.com/",
        "TokenType": "JWT",
    });
    let resp = agent()
        .post(XSTS_URL)
        .set("Content-Type", "application/json")
        .send_json(body);
    match resp {
        Ok(r) => {
            let v: Value = r.into_json().map_err(|e| crate::i18n::tf(format!("XSTS 响应解析失败: {}", e), format!("Failed to parse XSTS response: {}", e)))?;
            v.get("Token")
                .and_then(|x| x.as_str())
                .map(|s| s.to_string())
                .ok_or(crate::i18n::t("XSTS 缺少 Token", "XSTS response is missing Token").into())
        }
        Err(ureq::Error::Status(code, r)) => {
            let raw = r.into_string().unwrap_or_default();
            let body: Value = serde_json::from_str(&raw).unwrap_or(Value::Null);
            let xerr = body.get("XErr").and_then(|x| x.as_u64());
            let detail = match xerr {
                Some(2148937232) => crate::i18n::t("该账号没有 Xbox 档案（请先在 Xbox 官网登录一次）", "This account has no Xbox profile (sign in to xbox.com once first)"),
                Some(2148937235) => crate::i18n::t("账号为未成年或地区受限", "Account is a minor or region-restricted"),
                Some(2148937237) => crate::i18n::t("Xbox 登录被拦截", "Xbox sign-in was blocked"),
                _ => crate::i18n::t("XSTS 授权失败", "XSTS authorization failed"),
            };
            let snippet = raw.trim().chars().take(160).collect::<String>();
            Err(format!("{}（XErr {:?}, HTTP {}, {}）", detail, xerr, code, snippet))
        }
        Err(e) => Err(crate::i18n::tf(format!("XSTS 请求失败: {}", e), format!("XSTS request failed: {}", e))),
    }
}

/// 5. XSTS 令牌登录 Minecraft 服务，返回 MC 访问令牌
pub fn mc_login(xsts_token: &str, uhs: &str) -> Result<(String, u64), String> {
    let identity = format!("XBL3.0 x={};{}", uhs, xsts_token);
    let body = json!({ "identityToken": identity });
    let resp = agent()
        .post(MC_AUTH_URL)
        .set("Content-Type", "application/json")
        .send_json(body);
    match resp {
        Ok(r) => {
            let v: Value = r.into_json().map_err(|e| crate::i18n::tf(format!("MC 登录响应解析失败: {}", e), format!("Failed to parse Minecraft login response: {}", e)))?;
            let token = v.get("access_token").and_then(|x| x.as_str()).ok_or(crate::i18n::t("MC 缺少 access_token", "Minecraft response is missing access_token"))?;
            let expires = v.get("expires_in").and_then(|x| x.as_u64()).unwrap_or(86400);
            Ok((token.to_string(), expires))
        }
        Err(ureq::Error::Status(code, r)) => {
            let raw = r.into_string().unwrap_or_default();
            if code == 403 {
                Err(crate::i18n::t("Invalid app registration：当前客户端 ID 未通过 Mojang 审批，无法使用正版登录", "Invalid app registration: this client ID has not been approved by Mojang, online sign-in is unavailable").into())
            } else {
                Err(err_body(code, &raw))
            }
        }
        Err(e) => Err(crate::i18n::tf(format!("MC 登录请求失败: {}", e), format!("Minecraft login request failed: {}", e))),
    }
}

/// 6. 拉取玩家档案（404 = 没买游戏）
pub fn mc_profile(mc_token: &str) -> Result<(String, String), String> {
    let resp = agent().get(MC_PROFILE_URL).set("Authorization", &format!("Bearer {}", mc_token));
    match resp.call() {
        Ok(r) => {
            let v: Value = r.into_json().map_err(|e| crate::i18n::tf(format!("档案响应解析失败: {}", e), format!("Failed to parse profile response: {}", e)))?;
            let name = v.get("name").and_then(|x| x.as_str()).ok_or(crate::i18n::t("档案缺少 name", "Profile is missing name"))?;
            let id = v.get("id").and_then(|x| x.as_str()).ok_or(crate::i18n::t("档案缺少 id", "Profile is missing id"))?;
            Ok((name.to_string(), dash_uuid(id)))
        }
        Err(ureq::Error::Status(404, _)) => Err(crate::i18n::t("这个微软账号没有购买 Minecraft（未查到游戏档案）", "This Microsoft account does not own Minecraft (no game profile found)").into()),
        Err(ureq::Error::Status(code, r)) => {
            let raw = r.into_string().unwrap_or_default();
            Err(err_body(code, &raw))
        }
        Err(e) => Err(crate::i18n::tf(format!("获取玩家档案失败: {}", e), format!("Failed to fetch player profile: {}", e))),
    }
}

/// 刷新微软令牌（MC 令牌过期前用它换一次新的）
pub fn refresh_ms_token(client_id: &str, refresh_token: &str) -> Result<MsToken, String> {
    let resp = agent()
        .post(TOKEN_URL)
        .send_form(&[
            ("client_id", client_id),
            ("grant_type", "refresh_token"),
            ("refresh_token", refresh_token),
            ("scope", "XboxLive.signin offline_access"),
        ])
        .map_err(|e| crate::i18n::tf(format!("刷新令牌失败: {}", e), format!("Token refresh failed: {}", e)))?;
    let v: Value = resp.into_json().map_err(|e| crate::i18n::tf(format!("刷新响应解析失败: {}", e), format!("Failed to parse refresh response: {}", e)))?;
    let access = v.get("access_token").and_then(|x| x.as_str()).ok_or(crate::i18n::t("刷新缺少 access_token", "Refresh response is missing access_token"))?;
    Ok(MsToken {
        access_token: access.to_string(),
        refresh_token: v
            .get("refresh_token")
            .and_then(|x| x.as_str())
            .unwrap_or(refresh_token)
            .to_string(),
        expires_in: v.get("expires_in").and_then(|x| x.as_u64()).unwrap_or(3600),
    })
}

/// 32 位十六进制 UUID 补成 8-4-4-4-12 格式
pub fn dash_uuid(hex32: &str) -> String {
    let h = hex32.trim_matches('{').trim_matches('}');
    if h.len() != 32 {
        return hex32.to_string();
    }
    format!("{}-{}-{}-{}-{}", &h[0..8], &h[8..12], &h[12..16], &h[16..20], &h[20..32])
}

/// 一键走完整条链：微软令牌 → 存档账号
pub fn login_with_ms_token(
    ms: &MsToken,
    xuid: &str,
) -> Result<SavedAccount, String> {
    let xbl = xbl_authenticate(&ms.access_token).map_err(|e| format!("[Xbox Live] {}", e))?;
    let xsts = xsts_authorize(&xbl.token).map_err(|e| format!("[XSTS] {}", e))?;
    let (mc_token, mc_expires_in) = mc_login(&xsts, &xbl.uhs).map_err(|e| crate::i18n::tf(format!("[MC 登录] {}", e), format!("[MC login] {}", e)))?;
    let (name, uuid) = mc_profile(&mc_token).map_err(|e| crate::i18n::tf(format!("[玩家档案] {}", e), format!("[MC profile] {}", e)))?;
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    Ok(SavedAccount {
        kind: "microsoft".into(),
        username: name,
        uuid,
        mc_token,
        mc_expires_at: now + mc_expires_in,
        refresh_token: ms.refresh_token.clone(),
        ms_access: ms.access_token.clone(),
        xuid: if xuid.is_empty() { xbl.xuid.clone() } else { xuid.to_string() },
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn first_claim_legacy_object() {
        let v = json!([{ "u": "abc" }]);
        assert_eq!(first_claim(&v, "u").unwrap(), "abc");
    }

    #[test]
    fn first_claim_xui_flat() {
        let v = json!([{ "uhs": "123", "xid": "x9" }]);
        assert_eq!(first_claim(&v, "uhs").unwrap(), "123");
        assert_eq!(first_claim(&v, "xid").unwrap(), "x9");
    }

    #[test]
    fn first_claim_bare_string() {
        let v = json!(["bare"]);
        assert_eq!(first_claim(&v, "u").unwrap(), "bare");
    }
}
