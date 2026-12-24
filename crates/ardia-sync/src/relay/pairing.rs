use reqwest::{Method, StatusCode};
use serde::Deserialize;
use serde_json::json;

use super::{HTTP, REQUEST_TIMEOUT, RawResponse, Relay, RelayError, classify_error};

#[derive(Debug, Clone, Deserialize)]
pub struct PairOpenReply {
    pub slot_id: String,
    pub code: String,
    pub expires_at_ms: i64,
}

#[derive(Debug, Clone, Deserialize)]
pub struct PairJoinReply {
    pub slot_id: String,
    pub opener_payload: String,
    pub expires_at_ms: i64,
}

#[derive(Debug, Clone, Deserialize)]
pub struct PairPollReply {
    pub status: String,
    pub chain_tag: Option<String>,
    pub confirm_bundle: Option<String>,
    pub joiner_device_name: Option<String>,
    pub joiner_ed25519_pub: Option<String>,
    pub joiner_payload: Option<String>,
}

impl Relay {
    pub fn join_pairing_anonymous(
        base_url: &str,
        code: &str,
        device_name: &str,
        ed25519_pub: &str,
        joiner_payload: &str,
    ) -> Result<PairJoinReply, RelayError> {
        let (runtime, client) = HTTP.as_ref().ok_or(RelayError::Unavailable)?;
        let url = format!("{}/v1/pair/join", base_url.trim_end_matches('/'));
        let body = serde_json::to_vec(&json!({
            "code": code,
            "device_name": device_name,
            "ed25519_pub": ed25519_pub,
            "joiner_payload": joiner_payload,
        }))
        .map_err(|_| RelayError::Invalid)?;
        let resp = runtime.block_on(async move {
            let answer = client
                .post(url)
                .timeout(REQUEST_TIMEOUT)
                .header("content-type", "application/json")
                .body(body)
                .send()
                .await
                .map_err(|_| RelayError::Unavailable)?;
            let status = answer.status();
            let retry_after = answer
                .headers()
                .get("retry-after")
                .and_then(|v| v.to_str().ok())
                .and_then(|s| s.parse::<u64>().ok());
            let bytes = answer
                .bytes()
                .await
                .map_err(|_| RelayError::Unavailable)?
                .to_vec();
            Ok::<RawResponse, RelayError>(RawResponse {
                status,
                body: bytes,
                retry_after,
            })
        })?;
        if resp.status.is_success() {
            serde_json::from_slice(&resp.body).map_err(|_| RelayError::Invalid)
        } else if matches!(resp.status, StatusCode::NOT_FOUND | StatusCode::GONE) {
            Err(RelayError::PairingExpired)
        } else {
            Err(classify_error(resp.status, &resp.body, &resp.retry_after))
        }
    }

    pub fn poll_pairing_anonymous(
        base_url: &str,
        slot_id: &str,
        consume: bool,
    ) -> Result<PairPollReply, RelayError> {
        let (runtime, client) = HTTP.as_ref().ok_or(RelayError::Unavailable)?;
        let suffix = if consume { "?consume=true" } else { "" };
        let url = format!(
            "{}/v1/pair/{slot_id}/poll{suffix}",
            base_url.trim_end_matches('/')
        );
        let resp = runtime.block_on(async move {
            let answer = client
                .get(url)
                .timeout(REQUEST_TIMEOUT)
                .send()
                .await
                .map_err(|_| RelayError::Unavailable)?;
            let status = answer.status();
            let retry_after = answer
                .headers()
                .get("retry-after")
                .and_then(|v| v.to_str().ok())
                .and_then(|s| s.parse::<u64>().ok());
            let bytes = answer
                .bytes()
                .await
                .map_err(|_| RelayError::Unavailable)?
                .to_vec();
            Ok::<RawResponse, RelayError>(RawResponse {
                status,
                body: bytes,
                retry_after,
            })
        })?;
        if resp.status.is_success() {
            serde_json::from_slice(&resp.body).map_err(|_| RelayError::Invalid)
        } else if matches!(resp.status, StatusCode::NOT_FOUND | StatusCode::GONE) {
            Err(RelayError::PairingExpired)
        } else {
            Err(classify_error(resp.status, &resp.body, &resp.retry_after))
        }
    }

    pub fn open_pairing(&self, opener_payload: &str) -> Result<PairOpenReply, RelayError> {
        let body = serde_json::to_vec(&json!({
            "chain_tag": self.chain_tag,
            "opener_payload": opener_payload,
        }))
        .map_err(|_| RelayError::Invalid)?;
        let resp = self.signed_request(Method::POST, "/v1/pair/open", "", body, &[], None)?;
        if resp.status.is_success() {
            serde_json::from_slice(&resp.body).map_err(|_| RelayError::Invalid)
        } else {
            Err(classify_error(resp.status, &resp.body, &resp.retry_after))
        }
    }

    pub fn confirm_pairing(
        &self,
        slot_id: &str,
        new_device_id: &str,
        confirm_bundle: &str,
        wrapped_cdk: Option<&str>,
    ) -> Result<(), RelayError> {
        let path = format!("/v1/pair/{slot_id}/confirm");
        let body = serde_json::to_vec(&json!({
            "chain_tag": self.chain_tag,
            "new_device_id": new_device_id,
            "confirm_bundle": confirm_bundle,
            "wrapped_cdk": wrapped_cdk,
        }))
        .map_err(|_| RelayError::Invalid)?;
        let resp = self.signed_request(Method::POST, &path, "", body, &[], None)?;
        if resp.status.is_success() {
            Ok(())
        } else {
            Err(classify_error(resp.status, &resp.body, &resp.retry_after))
        }
    }
}
