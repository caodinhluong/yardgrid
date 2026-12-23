use axum::{
    extract::FromRequestParts,
    http::{header::AUTHORIZATION, request::Parts, StatusCode},
    Json,
};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use chrono::{Duration, Utc};
use hmac::{Hmac, Mac};
use pbkdf2::pbkdf2_hmac;
use rand::RngCore;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::Sha256;
use uuid::Uuid;

use crate::handlers::AppState;

type HmacSha256 = Hmac<Sha256>;

const PBKDF2_ROUNDS: u32 = 10_000;
const JWT_TTL_HOURS: i64 = 12;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    Viewer,
    CraneOperator,
    YardPlanner,
}

impl Role {
    pub fn from_str_role(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_uppercase().as_str() {
            "VIEWER" => Some(Self::Viewer),
            "CRANE_OPERATOR" => Some(Self::CraneOperator),
            "YARD_PLANNER" => Some(Self::YardPlanner),
            _ => None,
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Viewer => "VIEWER",
            Self::CraneOperator => "CRANE_OPERATOR",
            Self::YardPlanner => "YARD_PLANNER",
        }
    }

    pub fn rank(&self) -> u8 {
        match self {
            Self::Viewer => 1,
            Self::CraneOperator => 2,
            Self::YardPlanner => 3,
        }
    }

    pub fn has_at_least(&self, min: Role) -> bool {
        self.rank() >= min.rank()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JwtClaims {
    pub sub: String,
    pub email: String,
    pub full_name: String,
    pub role: String,
    pub exp: i64,
}

#[derive(Debug, Clone)]
pub struct AuthUser {
    pub id: Uuid,
    pub email: String,
    pub full_name: String,
    pub role: Role,
}

pub fn hash_password(password: &str) -> String {
    let mut salt = [0u8; 16];
    rand::thread_rng().fill_bytes(&mut salt);
    let mut derived = [0u8; 32];
    pbkdf2_hmac::<Sha256>(password.as_bytes(), &salt, PBKDF2_ROUNDS, &mut derived);
    format!(
        "pbkdf2_sha256${}${}${}",
        PBKDF2_ROUNDS,
        hex::encode(salt),
        hex::encode(derived)
    )
}

pub fn verify_password(password: &str, stored: &str) -> bool {
    let parts: Vec<&str> = stored.split('$').collect();
    if parts.len() != 4 || parts[0] != "pbkdf2_sha256" {
        return false;
    }
    let Ok(rounds) = parts[1].parse::<u32>() else {
        return false;
    };
    let Ok(salt) = hex::decode(parts[2]) else {
        return false;
    };
    let Ok(expected) = hex::decode(parts[3]) else {
        return false;
    };
    if expected.len() != 32 {
        return false;
    }
    let mut actual = [0u8; 32];
    pbkdf2_hmac::<Sha256>(password.as_bytes(), &salt, rounds, &mut actual);
    constant_time_eq(&actual, &expected)
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (x, y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

pub fn sign_jwt(
    user_id: Uuid,
    email: &str,
    full_name: &str,
    role: Role,
    secret: &str,
) -> Result<String, String> {
    let header_b64 = URL_SAFE_NO_PAD.encode(r#"{"alg":"HS256","typ":"JWT"}"#);
    let claims = JwtClaims {
        sub: user_id.to_string(),
        email: email.to_string(),
        full_name: full_name.to_string(),
        role: role.as_str().to_string(),
        exp: (Utc::now() + Duration::hours(JWT_TTL_HOURS)).timestamp(),
    };
    let payload_json = serde_json::to_vec(&claims).map_err(|e| e.to_string())?;
    let payload_b64 = URL_SAFE_NO_PAD.encode(payload_json);
    let signing_input = format!("{}.{}", header_b64, payload_b64);

    let mut mac =
        HmacSha256::new_from_slice(secret.as_bytes()).map_err(|e| format!("HMAC error: {}", e))?;
    mac.update(signing_input.as_bytes());
    let sig_b64 = URL_SAFE_NO_PAD.encode(mac.finalize().into_bytes());

    Ok(format!("{}.{}", signing_input, sig_b64))
}

pub fn verify_jwt(token: &str, secret: &str) -> Result<JwtClaims, String> {
    let parts: Vec<&str> = token.split('.').collect();
    if parts.len() != 3 {
        return Err("Malformed JWT".to_string());
    }
    let signing_input = format!("{}.{}", parts[0], parts[1]);
    let sig_bytes = URL_SAFE_NO_PAD
        .decode(parts[2])
        .map_err(|_| "Invalid JWT signature encoding".to_string())?;

    let mut mac =
        HmacSha256::new_from_slice(secret.as_bytes()).map_err(|e| format!("HMAC error: {}", e))?;
    mac.update(signing_input.as_bytes());
    let expected = mac.finalize().into_bytes();

    if !constant_time_eq(&sig_bytes, &expected) {
        return Err("Invalid JWT signature".to_string());
    }

    let payload_bytes = URL_SAFE_NO_PAD
        .decode(parts[1])
        .map_err(|_| "Invalid JWT payload encoding".to_string())?;
    let claims: JwtClaims =
        serde_json::from_slice(&payload_bytes).map_err(|_| "Invalid JWT payload".to_string())?;

    if claims.exp <= Utc::now().timestamp() {
        return Err("JWT token expired".to_string());
    }

    Ok(claims)
}

pub fn require_role(user: &AuthUser, min: Role) -> Result<(), (StatusCode, Json<Value>)> {
    if !user.role.has_at_least(min) {
        return Err((
            StatusCode::FORBIDDEN,
            Json(json!({
                "error": format!(
                    "Role {} lacks permission; requires {} or higher",
                    user.role.as_str(),
                    min.as_str()
                )
            })),
        ));
    }
    Ok(())
}

fn extract_token_from_parts(parts: &Parts) -> Option<String> {
    if let Some(auth_val) = parts.headers.get(AUTHORIZATION).and_then(|v| v.to_str().ok()) {
        if let Some(token) = auth_val.strip_prefix("Bearer ") {
            let trimmed = token.trim();
            if !trimmed.is_empty() {
                return Some(trimmed.to_string());
            }
        }
    }
    if let Some(query) = parts.uri.query() {
        for pair in query.split('&') {
            if let Some((k, v)) = pair.split_once('=') {
                if k == "token" && !v.trim().is_empty() {
                    return Some(v.trim().to_string());
                }
            }
        }
    }
    None
}

impl FromRequestParts<AppState> for AuthUser {
    type Rejection = (StatusCode, Json<Value>);

    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        let token = extract_token_from_parts(parts).ok_or_else(|| {
            (
                StatusCode::UNAUTHORIZED,
                Json(json!({ "error": "Missing authentication token" })),
            )
        })?;

        let claims = verify_jwt(&token, &state.jwt_secret).map_err(|msg| {
            (
                StatusCode::UNAUTHORIZED,
                Json(json!({ "error": msg })),
            )
        })?;

        let id = Uuid::parse_str(&claims.sub).map_err(|_| {
            (
                StatusCode::UNAUTHORIZED,
                Json(json!({ "error": "Invalid user subject in token" })),
            )
        })?;

        let role = Role::from_str_role(&claims.role).ok_or_else(|| {
            (
                StatusCode::UNAUTHORIZED,
                Json(json!({ "error": "Invalid role in token" })),
            )
        })?;

        Ok(AuthUser {
            id,
            email: claims.email,
            full_name: claims.full_name,
            role,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hashes_and_verifies_passwords_with_unique_salts() {
        let h1 = hash_password("Planner@2026");
        let h2 = hash_password("Planner@2026");
        assert_ne!(h1, h2, "each hash must use a unique random salt");
        assert!(verify_password("Planner@2026", &h1));
        assert!(verify_password("Planner@2026", &h2));
        assert!(!verify_password("WrongPass!", &h1));
        assert!(!verify_password("Planner@2026", "corrupt_hash"));
    }

    #[test]
    fn signs_verifies_and_rejects_tampered_hs256_jwt() {
        let uid = Uuid::new_v4();
        let secret = "yardgrid-test-secret";
        let token = sign_jwt(uid, "planner@haiphong-icd.vn", "Planner", Role::YardPlanner, secret)
            .expect("sign");

        let claims = verify_jwt(&token, secret).expect("verify");
        assert_eq!(claims.sub, uid.to_string());
        assert_eq!(claims.role, "YARD_PLANNER");

        // Wrong secret must fail
        assert!(verify_jwt(&token, "wrong-secret").is_err());

        // Tampered payload must fail
        let mut parts: Vec<&str> = token.split('.').collect();
        let fake_payload = URL_SAFE_NO_PAD.encode(r#"{"sub":"0","email":"x","full_name":"x","role":"YARD_PLANNER","exp":9999999999}"#);
        parts[1] = &fake_payload;
        assert!(verify_jwt(&parts.join("."), secret).is_err());
    }

    #[test]
    fn enforces_three_tier_terminal_rbac_hierarchy() {
        assert!(Role::YardPlanner.has_at_least(Role::YardPlanner));
        assert!(Role::YardPlanner.has_at_least(Role::CraneOperator));
        assert!(Role::YardPlanner.has_at_least(Role::Viewer));

        assert!(!Role::CraneOperator.has_at_least(Role::YardPlanner));
        assert!(Role::CraneOperator.has_at_least(Role::CraneOperator));
        assert!(Role::CraneOperator.has_at_least(Role::Viewer));

        assert!(!Role::Viewer.has_at_least(Role::CraneOperator));
        assert!(Role::Viewer.has_at_least(Role::Viewer));
    }

    #[test]
    fn rejects_expired_jwt_and_parses_roles_case_insensitively() {
        assert_eq!(Role::from_str_role("yard_planner"), Some(Role::YardPlanner));
        assert_eq!(Role::from_str_role(" CRANE_OPERATOR "), Some(Role::CraneOperator));
        assert_eq!(Role::from_str_role("UNKNOWN_ROLE"), None);

        let secret = "yardgrid-exp-secret";
        let header_b64 = URL_SAFE_NO_PAD.encode(r#"{"alg":"HS256","typ":"JWT"}"#);
        let expired_claims = JwtClaims {
            sub: Uuid::new_v4().to_string(),
            email: "old@haiphong-icd.vn".to_string(),
            full_name: "Expired".to_string(),
            role: "VIEWER".to_string(),
            exp: (Utc::now() - Duration::minutes(5)).timestamp(),
        };
        let payload_b64 = URL_SAFE_NO_PAD.encode(serde_json::to_vec(&expired_claims).unwrap());
        let signing_input = format!("{}.{}", header_b64, payload_b64);
        let mut mac = HmacSha256::new_from_slice(secret.as_bytes()).unwrap();
        mac.update(signing_input.as_bytes());
        let sig_b64 = URL_SAFE_NO_PAD.encode(mac.finalize().into_bytes());
        let expired_token = format!("{}.{}", signing_input, sig_b64);

        let err = verify_jwt(&expired_token, secret).unwrap_err();
        assert!(err.contains("expired"));
    }
}
