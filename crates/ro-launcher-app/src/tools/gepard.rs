use std::fs::File;
use std::io::{BufReader, Read};
use std::path::Path;

use sha2::{Digest, Sha256};

use crate::utils::find_file_case_insensitive;

pub const GEPARD_HONEY_SHA256: &str =
    "e2f624d2e3451e68e46783e86d75a8b6787567a96bd33357d74b184dfcec6c13";
pub const GEPARD_SAKURA_SHA256: &str =
    "db4653ddf6aea88a502f10e200a300a05e8e4d65e7cfe65eb5b2ff0779e2e4f5";

#[derive(Debug, Clone)]
pub struct GepardInspection {
    pub sha256: Option<String>,
}

pub fn inspect_gepard(game_dir: &Path) -> Option<GepardInspection> {
    let path = find_file_case_insensitive(game_dir, "gepard.dll")?;
    let sha256 = sha256_file(&path).ok();
    Some(GepardInspection { sha256 })
}

fn sha256_file(path: &Path) -> Result<String, String> {
    let file = File::open(path).map_err(|error| error.to_string())?;
    let mut reader = BufReader::new(file);
    let mut hasher = Sha256::new();
    let mut buffer = [0_u8; 128 * 1024];
    loop {
        let read = reader
            .read(&mut buffer)
            .map_err(|error| error.to_string())?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    Ok(format!("{:x}", hasher.finalize()))
}
