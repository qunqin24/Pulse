use pulse_model::Unavailability;
use pulse_platform::{Request, Response};
use sha2::{Digest, Sha256};

pub fn fingerprint(key: &str) -> String {
    format!("{:x}", Sha256::digest(key.as_bytes()))
}

pub fn bearer(url: impl Into<String>, key: &str) -> Request {
    let mut request = Request::get(url);
    request
        .headers
        .insert("Authorization".into(), format!("Bearer {key}"));
    request
        .headers
        .insert("Accept".into(), "application/json".into());
    request
}

pub fn classify(reply: Response, refused: Unavailability) -> Result<Vec<u8>, Unavailability> {
    match reply.status {
        200..=299 => Ok(reply.body),
        300..=399 | 401 | 403 => Err(refused),
        429 => Err(Unavailability::RateLimited),
        _ => Err(Unavailability::ServerError),
    }
}
