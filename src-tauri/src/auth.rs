use std::time::{Duration, Instant};

use anyhow::{anyhow, bail, Context, Result};
use serde::Serialize;
use serde_json::{json, Value};

use crate::models::{Account, AccountType, MicrosoftDeviceCode};
use crate::storage::Storage;

/// Public Microsoft Identity Platform client used by Prism Launcher for the device-code flow.
/// It is a native/public client, so no secret is embedded in the launcher.
pub const MSA_CLIENT_ID: &str = "c36a9fb6-4f2a-41ff-90bd-ae7cc92031eb";
const MSA_SCOPE: &str = "XboxLive.signin offline_access";
const DEVICE_CODE_URL: &str =
    "https://login.microsoftonline.com/consumers/oauth2/v2.0/devicecode";
const TOKEN_URL: &str = "https://login.microsoftonline.com/consumers/oauth2/v2.0/token";
const XBL_URL: &str = "https://user.auth.xboxlive.com/user/authenticate";
const XSTS_URL: &str = "https://xsts.auth.xboxlive.com/xsts/authorize";
const MC_LOGIN_URL: &str = "https://api.minecraftservices.com/authentication/login_with_xbox";
const MC_ENTITLEMENTS_URL: &str = "https://api.minecraftservices.com/entitlements/mcstore";
const MC_PROFILE_URL: &str = "https://api.minecraftservices.com/minecraft/profile";
const HTTP_TIMEOUT: Duration = Duration::from_secs(20);

#[derive(Debug, Clone)]
pub struct PendingDeviceFlow {
    pub device_code: String,
    pub interval: u64,
    pub expires_at: Instant,
    pub verification_uri: String,
    pub user_code: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MicrosoftPollResult {
    /// `pending`, `success`, or `error`
    pub status: String,
    pub account: Option<Account>,
    pub message: Option<String>,
    pub interval: Option<u64>,
}

impl MicrosoftPollResult {
    fn pending(message: &str, interval: u64) -> Self {
        Self {
            status: "pending".to_string(),
            account: None,
            message: Some(message.to_string()),
            interval: Some(interval),
        }
    }

    fn failed(message: impl Into<String>) -> Self {
        Self {
            status: "error".to_string(),
            account: None,
            message: Some(message.into()),
            interval: None,
        }
    }
}

pub async fn start_device_code(
    client: &reqwest::Client,
) -> Result<(MicrosoftDeviceCode, PendingDeviceFlow)> {
    let resp = client
        .post(DEVICE_CODE_URL)
        .timeout(HTTP_TIMEOUT)
        .form(&[("client_id", MSA_CLIENT_ID), ("scope", MSA_SCOPE)])
        .send()
        .await
        .context("Không kết nối được tới Microsoft login")?;

    let status = resp.status();
    let value: Value = resp
        .json()
        .await
        .context("Phản hồi Microsoft device-code không hợp lệ")?;

    if !status.is_success() {
        let desc = value
            .get("error_description")
            .and_then(Value::as_str)
            .unwrap_or("Microsoft từ chối yêu cầu đăng nhập");
        bail!("{}", desc);
    }

    let device_code = value
        .get("device_code")
        .and_then(Value::as_str)
        .ok_or_else(|| anyhow!("Microsoft không trả về device_code"))?
        .to_string();
    let user_code = value
        .get("user_code")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    let verification_uri = value
        .get("verification_uri")
        .and_then(Value::as_str)
        .unwrap_or("https://www.microsoft.com/link")
        .to_string();
    let expires_in = value
        .get("expires_in")
        .and_then(Value::as_u64)
        .unwrap_or(900);
    let interval = value.get("interval").and_then(Value::as_u64).unwrap_or(5);
    let message = value
        .get("message")
        .and_then(Value::as_str)
        .unwrap_or("Mở trang Microsoft và nhập mã hiển thị để đăng nhập.")
        .to_string();

    let flow_id = uuid::Uuid::new_v4().to_string();
    let flow = PendingDeviceFlow {
        device_code: device_code.clone(),
        interval,
        expires_at: Instant::now() + Duration::from_secs(expires_in),
        verification_uri: verification_uri.clone(),
        user_code: user_code.clone(),
    };

    Ok((
        MicrosoftDeviceCode {
            flow_id,
            user_code,
            verification_uri,
            expires_in,
            interval,
            message,
        },
        flow,
    ))
}

pub async fn poll_device_code(
    storage: &Storage,
    client: &reqwest::Client,
    flow: &PendingDeviceFlow,
) -> Result<MicrosoftPollResult> {
    if Instant::now() > flow.expires_at {
        return Ok(MicrosoftPollResult::failed(
            "Mã đăng nhập đã hết hạn. Hãy tạo mã mới.",
        ));
    }

    let resp = client
        .post(TOKEN_URL)
        .timeout(HTTP_TIMEOUT)
        .form(&[
            ("client_id", MSA_CLIENT_ID),
            ("scope", MSA_SCOPE),
            ("grant_type", "urn:ietf:params:oauth:grant-type:device_code"),
            ("device_code", flow.device_code.as_str()),
        ])
        .send()
        .await
        .context("Không kiểm tra được trạng thái đăng nhập Microsoft")?;

    let status = resp.status();
    let value: Value = resp
        .json()
        .await
        .context("Phản hồi Microsoft token không hợp lệ")?;

    if status.is_success() {
        return finish_login(storage, client, &value, value.get("expires_in").and_then(Value::as_u64).unwrap_or(3600)).await;
    }

    let error = value
        .get("error")
        .and_then(Value::as_str)
        .unwrap_or("unknown_error");
    let description = value
        .get("error_description")
        .and_then(Value::as_str)
        .unwrap_or("");

    match error {
        "authorization_pending" => Ok(MicrosoftPollResult::pending(
            "Đang chờ bạn xác nhận trên trang Microsoft...",
            flow.interval,
        )),
        "slow_down" => Ok(MicrosoftPollResult::pending(
            "Microsoft yêu cầu chờ thêm vài giây...",
            flow.interval + 5,
        )),
        "expired_token" => Ok(MicrosoftPollResult::failed(
            "Mã đăng nhập đã hết hạn. Hãy tạo mã mới.",
        )),
        "authorization_declined" => Ok(MicrosoftPollResult::failed(
            "Bạn đã từ chối đăng nhập trên trang Microsoft.",
        )),
        "bad_verification_code" => Ok(MicrosoftPollResult::failed(
            "Mã xác minh không hợp lệ. Hãy tạo mã mới.",
        )),
        other => Ok(MicrosoftPollResult::failed(format!(
            "{}: {}",
            other,
            description.trim()
        ))),
    }
}

/// Refreshes an expired Microsoft access token and re-runs the Xbox/Minecraft chain.
pub async fn ensure_fresh_account(
    storage: &Storage,
    client: &reqwest::Client,
    account: &Account,
) -> Result<Account> {
    if account.account_type != AccountType::Microsoft {
        return Ok(account.clone());
    }

    let now = chrono::Utc::now().timestamp();
    if account
        .access_token
        .as_deref()
        .map(str::trim)
        .filter(|t| !t.is_empty())
        .is_some()
        && account.expires_at.map(|e| e > now + 300).unwrap_or(false)
    {
        return Ok(account.clone());
    }

    let refresh_token = account
        .refresh_token
        .clone()
        .filter(|t| !t.trim().is_empty())
        .ok_or_else(|| {
            anyhow!(
                "Phiên Microsoft đã hết hạn và không có refresh token. Hãy đăng nhập lại tài khoản '{}'.",
                account.username
            )
        })?;

    let resp = client
        .post(TOKEN_URL)
        .timeout(HTTP_TIMEOUT)
        .form(&[
            ("client_id", MSA_CLIENT_ID),
            ("scope", MSA_SCOPE),
            ("grant_type", "refresh_token"),
            ("refresh_token", refresh_token.as_str()),
        ])
        .send()
        .await
        .context("Không làm mới được phiên Microsoft")?;

    let status = resp.status();
    let value: Value = resp
        .json()
        .await
        .context("Phản hồi refresh token Microsoft không hợp lệ")?;

    if !status.is_success() {
        let desc = value
            .get("error_description")
            .and_then(Value::as_str)
            .unwrap_or("Refresh token Microsoft không còn hợp lệ");
        bail!(
            "Phiên Microsoft đã hết hạn ({}). Hãy đăng nhập lại tài khoản '{}'.",
            desc,
            account.username
        );
    }

    let expires_in = value.get("expires_in").and_then(Value::as_u64).unwrap_or(3600);
    // When refreshing, Microsoft may not return a new refresh token. Keep the old one.
    let mut merged = value;
    if merged.get("refresh_token").is_none() {
        if let Some(obj) = merged.as_object_mut() {
            obj.insert("refresh_token".to_string(), json!(refresh_token));
        }
    }
    let res = finish_login(storage, client, &merged, expires_in).await?;
    match res.account {
        Some(account) => Ok(account),
        None => bail!(
            "{}",
            res.message.unwrap_or_else(|| "Không làm mới được phiên Microsoft".to_string())
        ),
    }
}

async fn finish_login(
    storage: &Storage,
    client: &reqwest::Client,
    token_json: &Value,
    expires_in: u64,
) -> Result<MicrosoftPollResult> {
    let ms_access = token_json
        .get("access_token")
        .and_then(Value::as_str)
        .ok_or_else(|| anyhow!("Microsoft không trả về access_token"))?;
    let ms_refresh = token_json
        .get("refresh_token")
        .and_then(Value::as_str)
        .map(str::to_string);

    let (xbl_token, _uhs) = authenticate_xbox_live(client, ms_access).await?;
    let (xsts_token, xuid) = authorize_xsts(client, &xbl_token).await?;
    let (mc_access, mc_expires_in) = login_minecraft(client, &xsts_token).await?;
    ensure_minecraft_entitlement(client, &mc_access).await?;
    let (uuid, username, skin_url, skin_model) = fetch_minecraft_profile(client, &mc_access).await?;

    let _ = expires_in;
    let account = storage.upsert_microsoft_account(
        &username,
        &uuid,
        skin_url,
        mc_access,
        ms_refresh,
        chrono::Utc::now().timestamp() + mc_expires_in as i64,
        xuid,
    )?;

    // Keep the preferred classic/slim model from Mojang profile when the account is new.
    let account = if account.skin_path.is_none() {
        let mut updated = account;
        if let Some(model) = skin_model {
            updated.skin_model = Some(model);
            let _ = storage.set_account_skin_model_only(&updated.id, &updated.skin_model);
        }
        updated
    } else {
        account
    };

    Ok(MicrosoftPollResult {
        status: "success".to_string(),
        account: Some(account),
        message: Some("Đăng nhập Microsoft thành công!".to_string()),
        interval: None,
    })
}

async fn authenticate_xbox_live(
    client: &reqwest::Client,
    ms_access_token: &str,
) -> Result<(String, String)> {
    let body = json!({
        "Properties": {
            "AuthMethod": "RPS",
            "SiteName": "user.auth.xboxlive.com",
            "RpsTicket": format!("d={}", ms_access_token)
        },
        "RelyingParty": "http://auth.xboxlive.com",
        "TokenType": "JWT"
    });

    let resp = client
        .post(XBL_URL)
        .timeout(HTTP_TIMEOUT)
        .json(&body)
        .send()
        .await
        .context("Không kết nối được Xbox Live")?;
    let status = resp.status();
    let value: Value = resp.json().await.unwrap_or(Value::Null);
    if !status.is_success() {
        bail!("Xbox Live từ chối đăng nhập (HTTP {})", status);
    }

    let token = value
        .get("Token")
        .and_then(Value::as_str)
        .ok_or_else(|| anyhow!("Xbox Live không trả về token"))?
        .to_string();
    let uhs = value
        .pointer("/DisplayClaims/xui/0/uhs")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();

    Ok((token, uhs))
}

async fn authorize_xsts(client: &reqwest::Client, xbl_token: &str) -> Result<(String, Option<String>)> {
    let body = json!({
        "Properties": {
            "SandboxId": "RETAIL",
            "UserTokens": [xbl_token]
        },
        "RelyingParty": "rp://api.minecraftservices.com/",
        "TokenType": "JWT"
    });

    let resp = client
        .post(XSTS_URL)
        .timeout(HTTP_TIMEOUT)
        .json(&body)
        .send()
        .await
        .context("Không kết nối được Xbox XSTS")?;
    let status = resp.status();
    let value: Value = resp.json().await.unwrap_or(Value::Null);

    if !status.is_success() {
        let xerr = value.get("XErr").and_then(Value::as_u64);
        if let Some(code) = xerr {
            let message = match code {
                2148916233 => "Tài khoản Microsoft này chưa có Xbox profile. Hãy đăng nhập vào Xbox.com để tạo profile, sau đó thử lại.",
                2148916235 => "Xbox Live không khả dụng tại khu vực của tài khoản này.",
                2148916236 | 2148916237 => "Tài khoản Xbox này cần xác minh người lớn (tài khoản trẻ em).",
                2148916238 => "Tài khoản trẻ em cần được thêm vào Family trên Xbox.com trước khi chơi Minecraft Java.",
                _ => "Xbox từ chối đăng nhập (XErr). Hãy kiểm tra tài khoản Xbox của bạn.",
            };
            bail!("{} (XErr {})", message, code);
        }
        bail!("Xbox XSTS từ chối đăng nhập (HTTP {})", status);
    }

    let token = value
        .get("Token")
        .and_then(Value::as_str)
        .ok_or_else(|| anyhow!("XSTS không trả về token"))?
        .to_string();
    let xuid = value
        .pointer("/DisplayClaims/xui/0/xid")
        .and_then(Value::as_str)
        .map(str::to_string);

    Ok((token, xuid))
}

async fn login_minecraft(client: &reqwest::Client, xsts_token: &str) -> Result<(String, u64)> {
    let resp = client
        .post(MC_LOGIN_URL)
        .timeout(HTTP_TIMEOUT)
        .json(&json!({ "identityToken": format!("XBL3.0 x=;{}", xsts_token) }))
        .send()
        .await
        .context("Không kết nối được Minecraft authentication")?;
    let status = resp.status();
    let value: Value = resp.json().await.unwrap_or(Value::Null);
    if !status.is_success() {
        bail!(
            "Minecraft authentication từ chối (HTTP {}). Tài khoản có thể chưa sở hữu Minecraft Java Edition.",
            status
        );
    }

    let token = value
        .get("access_token")
        .and_then(Value::as_str)
        .ok_or_else(|| anyhow!("Minecraft không trả về access_token"))?
        .to_string();
    let expires_in = value.get("expires_in").and_then(Value::as_u64).unwrap_or(86_400);
    Ok((token, expires_in))
}

async fn ensure_minecraft_entitlement(client: &reqwest::Client, mc_access: &str) -> Result<()> {
    let resp = client
        .get(MC_ENTITLEMENTS_URL)
        .timeout(HTTP_TIMEOUT)
        .bearer_auth(mc_access)
        .send()
        .await
        .context("Không kiểm tra được quyền sở hữu Minecraft")?;

    if !resp.status().is_success() {
        // Some accounts still work even if the entitlement endpoint is temporarily unavailable,
        // so only fail hard on an explicit empty ownership list below.
        return Ok(());
    }

    let value: Value = resp.json().await.unwrap_or(Value::Null);
    let has_items = value
        .get("items")
        .and_then(Value::as_array)
        .map(|items| !items.is_empty())
        .unwrap_or(false);
    let has_products = value
        .get("signature")
        .and_then(Value::as_str)
        .map(|s| !s.is_empty())
        .unwrap_or(false);
    if !has_items && !has_products {
        bail!("Tài khoản Microsoft này chưa sở hữu Minecraft Java Edition (không có entitlement).");
    }
    Ok(())
}

async fn fetch_minecraft_profile(
    client: &reqwest::Client,
    mc_access: &str,
) -> Result<(String, String, Option<String>, Option<String>)> {
    let resp = client
        .get(MC_PROFILE_URL)
        .timeout(HTTP_TIMEOUT)
        .bearer_auth(mc_access)
        .send()
        .await
        .context("Không tải được Minecraft profile")?;
    let status = resp.status();
    let value: Value = resp.json().await.unwrap_or(Value::Null);
    if !status.is_success() {
        bail!(
            "Không lấy được Minecraft profile (HTTP {}). Tài khoản có thể chưa tạo profile.",
            status
        );
    }

    let uuid = value
        .get("id")
        .and_then(Value::as_str)
        .ok_or_else(|| anyhow!("Minecraft profile thiếu UUID"))?
        .to_string();
    let username = value
        .get("name")
        .and_then(Value::as_str)
        .ok_or_else(|| anyhow!("Minecraft profile thiếu username"))?
        .to_string();

    let skins = value.get("skins").and_then(Value::as_array);
    let active_skin = skins.and_then(|arr| {
        arr.iter()
            .find(|s| {
                s.get("state")
                    .and_then(Value::as_str)
                    .map(|st| st.eq_ignore_ascii_case("ACTIVE"))
                    .unwrap_or(false)
            })
            .or_else(|| arr.first())
    });
    let skin_url = active_skin
        .and_then(|s| s.get("url"))
        .and_then(Value::as_str)
        .map(str::to_string);
    let skin_model = active_skin
        .and_then(|s| s.get("variant"))
        .and_then(Value::as_str)
        .map(|v| {
            if v.eq_ignore_ascii_case("slim") {
                "slim".to_string()
            } else {
                "classic".to_string()
            }
        });

    Ok((uuid, username, skin_url, skin_model))
}

// ============================================================================
// Custom Yggdrasil / Authlib-Injector Auth Server (Ely.by / UmeAuth style)
// ============================================================================

fn normalize_auth_server_url(raw: &str) -> Result<String> {
    let trimmed = raw.trim().trim_end_matches('/');
    if trimmed.is_empty() {
        bail!("Vui lòng nhập địa chỉ Auth Server (ví dụ http://127.0.0.1:8080 hoặc https://auth.yourdomain.com).");
    }
    if !trimmed.starts_with("http://") && !trimmed.starts_with("https://") {
        bail!("URL Auth Server phải bắt đầu bằng http:// hoặc https://");
    }
    Ok(trimmed.to_string())
}

fn format_dashed_uuid(raw: &str) -> String {
    let clean = raw.replace('-', "");
    if clean.len() == 32 {
        format!(
            "{}-{}-{}-{}-{}",
            &clean[0..8],
            &clean[8..12],
            &clean[12..16],
            &clean[16..20],
            &clean[20..32]
        )
    } else {
        raw.to_string()
    }
}

/// Logs in or registers on a Yggdrasil / UmeAuth server and saves the account locally.
pub async fn yggdrasil_authenticate(
    storage: &Storage,
    client: &reqwest::Client,
    server_url: &str,
    username: &str,
    password: &str,
    is_register: bool,
) -> Result<Account> {
    let base = normalize_auth_server_url(server_url)?;
    let endpoint = if is_register {
        format!("{}/api/register", base)
    } else {
        format!("{}/authserver/authenticate", base)
    };
    let client_token = uuid::Uuid::new_v4().simple().to_string();

    let resp = client
        .post(&endpoint)
        .timeout(HTTP_TIMEOUT)
        .json(&serde_json::json!({
            "agent": { "name": "Minecraft", "version": 1 },
            "username": username.trim(),
            "password": password,
            "clientToken": client_token,
            "requestUser": false
        }))
        .send()
        .await
        .with_context(|| format!("Không kết nối được tới Auth Server {}", base))?;

    let status = resp.status();
    let body: Value = resp.json().await.unwrap_or(Value::Null);
    if !status.is_success() {
        let msg = body
            .get("errorMessage")
            .and_then(Value::as_str)
            .unwrap_or("Đăng nhập/đăng ký thất bại.");
        bail!("{} (HTTP {})", msg, status.as_u16());
    }

    let access_token = body
        .get("accessToken")
        .and_then(Value::as_str)
        .ok_or_else(|| anyhow!("Auth Server không trả về accessToken"))?
        .to_string();
    let returned_client_token = body
        .get("clientToken")
        .and_then(Value::as_str)
        .unwrap_or(&client_token)
        .to_string();
    let profile = body
        .get("selectedProfile")
        .ok_or_else(|| anyhow!("Auth Server không trả về selectedProfile"))?;
    let raw_uuid = profile
        .get("id")
        .and_then(Value::as_str)
        .ok_or_else(|| anyhow!("Profile thiếu UUID"))?;
    let profile_name = profile
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or(username.trim());

    let account = storage.upsert_custom_server_account(
        profile_name,
        &format_dashed_uuid(raw_uuid),
        &base,
        access_token,
        returned_client_token,
    )?;
    let _ = storage.set_active_account(Some(account.id.clone()));
    Ok(account)
}

/// Validates (and refreshes if needed) a custom Yggdrasil account token before launching Minecraft.
pub async fn ensure_fresh_yggdrasil_account(
    storage: &Storage,
    client: &reqwest::Client,
    account: &Account,
) -> Result<Account> {
    let base = account
        .auth_server_url
        .as_deref()
        .ok_or_else(|| anyhow!("Tài khoản server riêng thiếu authServerUrl"))?
        .trim_end_matches('/');
    let access_token = account
        .access_token
        .as_deref()
        .filter(|s| !s.is_empty())
        .ok_or_else(|| anyhow!("Tài khoản chưa có accessToken, hãy đăng nhập lại."))?;

    let validate_resp = client
        .post(format!("{}/authserver/validate", base))
        .timeout(HTTP_TIMEOUT)
        .json(&serde_json::json!({
            "accessToken": access_token,
            "clientToken": account.client_token,
        }))
        .send()
        .await;

    if let Ok(r) = validate_resp {
        if r.status().is_success() {
            return Ok(account.clone());
        }
    }

    // Try refreshing the token
    let refresh_resp = client
        .post(format!("{}/authserver/refresh", base))
        .timeout(HTTP_TIMEOUT)
        .json(&serde_json::json!({
            "accessToken": access_token,
            "clientToken": account.client_token,
        }))
        .send()
        .await
        .with_context(|| format!("Không kết nối được tới Auth Server {}", base))?;

    if !refresh_resp.status().is_success() {
        bail!("Phiên đăng nhập server riêng đã hết hạn — hãy đăng nhập lại trong mục Accounts.");
    }
    let body: Value = refresh_resp.json().await.unwrap_or(Value::Null);
    let new_token = body
        .get("accessToken")
        .and_then(Value::as_str)
        .ok_or_else(|| anyhow!("Auth Server không trả về accessToken mới"))?
        .to_string();
    let new_client = body
        .get("clientToken")
        .and_then(Value::as_str)
        .map(str::to_string)
        .or_else(|| account.client_token.clone())
        .unwrap_or_else(|| uuid::Uuid::new_v4().simple().to_string());

    storage.upsert_custom_server_account(
        &account.username,
        &account.uuid,
        base,
        new_token,
        new_client,
    )
}

/// Ensures `authlib-injector.jar` is cached in `<cache_dir>/authlib-injector.jar`
/// so Minecraft authenticates against the custom Yggdrasil server automatically.
pub async fn ensure_authlib_injector_jar(
    client: &reqwest::Client,
    cache_dir: &std::path::Path,
) -> Result<std::path::PathBuf> {
    let jar_path = cache_dir.join("authlib-injector.jar");
    if jar_path.is_file() && std::fs::metadata(&jar_path).map(|m| m.len() > 50_000).unwrap_or(false)
    {
        return Ok(jar_path);
    }

    let meta_resp = client
        .get("https://authlib-injector.yushi.moe/artifact/latest.json")
        .timeout(HTTP_TIMEOUT)
        .send()
        .await
        .context("Không lấy được metadata authlib-injector")?;
    if !meta_resp.status().is_success() {
        bail!("authlib-injector metadata trả về HTTP {}", meta_resp.status());
    }
    let meta: Value = meta_resp.json().await.unwrap_or(Value::Null);
    let dl_url = meta
        .get("download_url")
        .and_then(Value::as_str)
        .ok_or_else(|| anyhow!("Metadata authlib-injector thiếu download_url"))?;

    let bytes = client
        .get(dl_url)
        .timeout(Duration::from_secs(60))
        .send()
        .await
        .context("Không tải được authlib-injector.jar")?
        .bytes()
        .await?;

    if let Some(parent) = jar_path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(&jar_path, &bytes)?;
    Ok(jar_path)
}
