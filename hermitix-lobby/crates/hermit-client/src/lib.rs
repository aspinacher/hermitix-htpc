
//! 服务端 HTTP 客户端（E2/E3 使用）：wire 类型与 Java 端 camelCase 对齐。

pub mod admin;
pub mod discovery;
pub mod emu_templates;

use hermit_core::{HermitError, HermitResult};
use serde::Deserialize;

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UserWire {
    pub id: String,
    pub username: String,
    pub email: Option<String>,
    pub display_name: Option<String>,
    pub role: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TokenPairWire {
    pub access_token: String,
    pub refresh_token: String,
    pub expires_in_secs: u64,
    pub device_id: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AuthWire {
    pub user: UserWire,
    pub token_pair: TokenPairWire,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeviceWire {
    pub id: String,
    pub name: String,
    pub platform: String,
    pub revoked: bool,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DevicesWire {
    pub devices: Vec<DeviceWire>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VersionWire {
    pub service: String,
    pub version: String,
}


pub struct AuthClient {
    base: String,
    http: reqwest::blocking::Client,
}

impl AuthClient {
    pub fn new(base_url: &str) -> Self {
        Self {
            base: base_url.trim_end_matches('/').to_string(),
            http: reqwest::blocking::Client::builder().timeout(std::time::Duration::from_secs(15)).build()
                .unwrap_or_else(|_| reqwest::blocking::Client::new()),
        }
    }

    fn map_err(e: reqwest::Error) -> HermitError {
        if let Some(status) = e.status() {
            match status.as_u16() {
                401 => HermitError::Unauthorized,
                403 => HermitError::Forbidden,
                409 => HermitError::Conflict(String::from("conflict")),
                429 => HermitError::RateLimited { retry_after_secs: None },
                _ => HermitError::External { service: String::from("server"), message: e.to_string() },
            }
        } else {
            HermitError::External { service: String::from("server"), message: e.to_string() }
        }
    }

/// 探测服务端可达性。
    /// 通用 GET（带鉴权），供 hermit-sync 使用。
    pub fn get_json<T: serde::de::DeserializeOwned>(&self, path: &str, token: &str) -> HermitResult<T> {
        self.http.get(self.base.clone() + path)
            .bearer_auth(token)
            .send()
            .map_err(Self::map_err)?
            .error_for_status()
            .map_err(Self::map_err)?
            .json::<T>()
            .map_err(Self::map_err)
    }

    /// 服务端版本探测（/api/meta/version，免鉴权）——客户端版本对齐自检。
    pub fn server_version(&self) -> HermitResult<VersionWire> {
        self.http.get(self.base.clone() + "/api/meta/version")
            .send()
            .map_err(Self::map_err)?
            .error_for_status()
            .map_err(Self::map_err)?
            .json::<VersionWire>()
            .map_err(Self::map_err)
    }

    /// 通用 POST（JSON 体），供 hermit-sync 使用。
    pub fn post_json<T: serde::de::DeserializeOwned, B: serde::Serialize>(&self, path: &str, body: &B, token: Option<&str>) -> HermitResult<T> {
        let mut req = self.http.post(self.base.clone() + path)
            .json(body);
        if let Some(t) = token {
            req = req.bearer_auth(t);
        }
        req
            .send()
            .map_err(Self::map_err)?
            .error_for_status()
            .map_err(Self::map_err)?
            .json::<T>()
            .map_err(Self::map_err)
    }

    /// 通用 PUT（JSON 体），供管理 API 使用。
    pub fn put_json<T: serde::de::DeserializeOwned, B: serde::Serialize>(&self, path: &str, body: &B, token: &str) -> HermitResult<T> {
        self.http.put(self.base.clone() + path)
            .bearer_auth(token)
            .json(body)
            .send()
            .map_err(Self::map_err)?
            .error_for_status()
            .map_err(Self::map_err)?
            .json::<T>()
            .map_err(Self::map_err)
    }

    pub fn health(&self) -> bool {
        self.http.get(self.base.clone() + "/healthz")
            .send()
            .map(|r| r.status().is_success())
            .unwrap_or(false)
    }

    pub fn register(&self, username: &str, password: &str, email: Option<&str>, device_name: Option<&str>) -> HermitResult<AuthWire> {
        let resp = self.http.post(self.base.clone() + "/api/auth/register")
            .json(&serde_json::json!({ "username": username, "password": password, "email": email, "deviceName": device_name }))
            .send()
            .map_err(Self::map_err)?;
        resp.error_for_status()
            .map_err(Self::map_err)?
            .json::<AuthWire>()
            .map_err(Self::map_err)
    }

    pub fn login(&self, username: &str, password: &str, device_name: Option<&str>) -> HermitResult<AuthWire> {
        let resp = self.http.post(self.base.clone() + "/api/auth/login")
            .json(&serde_json::json!({ "username": username, "password": password, "deviceName": device_name }))
            .send()
            .map_err(Self::map_err)?;
        resp.error_for_status()
            .map_err(Self::map_err)?
            .json::<AuthWire>()
            .map_err(Self::map_err)
    }

    pub fn refresh(&self, refresh_token: &str) -> HermitResult<TokenPairWire> {
        let resp = self.http.post(self.base.clone() + "/api/auth/refresh")
            .json(&serde_json::json!({ "refreshToken": refresh_token }))
            .send()
            .map_err(Self::map_err)?;
        resp.error_for_status()
            .map_err(Self::map_err)?
            .json::<TokenPairWire>()
            .map_err(Self::map_err)
    }

    pub fn devices(&self, access_token: &str) -> HermitResult<Vec<DeviceWire>> {
        let resp = self.http.get(self.base.clone() + "/api/devices")
            .bearer_auth(access_token)
            .send()
            .map_err(Self::map_err)?;
        resp.error_for_status()
            .map_err(Self::map_err)?
            .json::<DevicesWire>()
            .map(|w| w.devices)
            .map_err(Self::map_err)
    }

    pub fn revoke_device(&self, access_token: &str, device_id: &str) -> HermitResult<()> {
        let resp = self.http.post(self.base.clone() + "/api/devices/" + device_id + "/revoke")
            .bearer_auth(access_token)
            .send()
            .map_err(Self::map_err)?;
        resp.error_for_status().map_err(Self::map_err)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wire_deserializes_camel_case() {
        let json = "{\"user\":{\"id\":\"u1\",\"username\":\"u1\",\"email\":\"a@b.c\",\"displayName\":\"A\",\"role\":\"user\"},\"tokenPair\":{\"accessToken\":\"at\",\"refreshToken\":\"rt\",\"expiresInSecs\":1800,\"deviceId\":\"d1\"}}";
        let w: AuthWire = serde_json::from_str(json).unwrap();
        assert_eq!(w.token_pair.access_token, "at");
        assert_eq!(w.user.username, "u1");
        assert_eq!(w.user.email.as_deref(), Some("a@b.c"));
        assert_eq!(w.user.display_name.as_deref(), Some("A"));
    }

    #[test]
    fn wire_deserializes_null_email_and_display() {
        let json = "{\"user\":{\"id\":\"u2\",\"username\":\"u2\",\"email\":null,\"displayName\":null,\"role\":\"admin\"},\"tokenPair\":{\"accessToken\":\"at\",\"refreshToken\":\"rt\",\"expiresInSecs\":60,\"deviceId\":\"d2\"}}";
        let w: AuthWire = serde_json::from_str(json).unwrap();
        assert!(w.user.email.is_none());
        assert!(w.user.display_name.is_none());
    }
}
