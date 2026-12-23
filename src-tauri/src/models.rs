use base64::{engine::general_purpose::STANDARD, Engine};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    path::{Path, PathBuf},
};

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelEntry {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub path: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelPack {
    pub name: String,
    #[serde(default)]
    pub idle: Option<String>,
    #[serde(default)]
    pub blink: Option<String>,
    #[serde(default)]
    pub talk: Option<String>,
    #[serde(default, alias = "blink_talk")]
    pub blink_talk: Option<String>,
    #[serde(default)]
    pub angry: Option<String>,
    #[serde(default)]
    pub happy: Option<String>,
    #[serde(default)]
    pub excited: Option<String>,
    #[serde(default)]
    pub blush: Option<String>,
    #[serde(default)]
    pub sad: Option<String>,
    #[serde(default)]
    pub encouraging: Option<String>,
    #[serde(default)]
    pub surprised: Option<String>,
    #[serde(default)]
    pub wink: Option<String>,
    #[serde(default)]
    pub pout: Option<String>,
    #[serde(default)]
    pub sleepy: Option<String>,
    #[serde(default)]
    pub thinking: Option<String>,
    #[serde(default)]
    pub calm: Option<String>,
    // Optional layered fake-Live2D parts
    #[serde(default)]
    pub body: Option<String>,
    #[serde(default)]
    pub hair: Option<String>,
    #[serde(default)]
    pub eyes: Option<String>,
    #[serde(default)]
    pub mouth: Option<String>,
    #[serde(default, alias = "blush_overlay")]
    pub blush_overlay: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Upload2DPackInput {
    pub name: String,
    pub idle_base64: String,
    pub blink_base64: String,
    pub talk_base64: String,
    pub blink_talk_base64: String,
    #[serde(default)]
    pub angry_base64: Option<String>,
    #[serde(default)]
    pub excited_base64: Option<String>,
    #[serde(default)]
    pub blush_base64: Option<String>,
    #[serde(default)]
    pub surprised_base64: Option<String>,
    #[serde(default)]
    pub wink_base64: Option<String>,
    #[serde(default)]
    pub pout_base64: Option<String>,
    #[serde(default)]
    pub sleepy_base64: Option<String>,
}

fn sanitize_model_name(name: &str) -> Result<String, String> {
    let cleaned: String = name
        .trim()
        .chars()
        .map(|ch| {
            if ch.is_ascii_alphanumeric() || ch == '-' || ch == '_' || ch == ' ' {
                ch
            } else {
                '_'
            }
        })
        .collect();
    let trimmed = cleaned.trim().trim_matches('.').to_string();
    if trimmed.is_empty() {
        return Err("Please enter a valid model name".into());
    }
    Ok(trimmed)
}

fn decode_data_or_base64(raw: &str) -> Result<Vec<u8>, String> {
    let payload = raw
        .split_once(',')
        .map(|(_, rest)| rest)
        .unwrap_or(raw)
        .trim();
    STANDARD
        .decode(payload)
        .map_err(|error| format!("Invalid uploaded file data: {error}"))
}

fn image_data_url(directory: &Path, filename: &str) -> Result<String, String> {
    let path = Path::new(filename);
    if path.components().count() != 1
        || path.file_name().and_then(|component| component.to_str()) != Some(filename)
        || !path
            .extension()
            .is_some_and(|extension| extension.eq_ignore_ascii_case("png"))
    {
        return Err("2D model image references must be PNG filenames in the model folder".into());
    }
    let bytes = fs::read(directory.join(path))
        .map_err(|error| format!("Could not read model image {filename}: {error}"))?;
    Ok(format!("data:image/png;base64,{}", STANDARD.encode(bytes)))
}

pub fn scan_models(root: &Path) -> Result<Vec<ModelEntry>, String> {
    fs::create_dir_all(root).map_err(|error| error.to_string())?;
    let mut found = vec![ModelEntry {
        id: "default".into(),
        name: "Aether (default 2D)".into(),
        kind: "2d".into(),
        path: "default".into(),
    }];
    let two_d = root.join("2d");
    fs::create_dir_all(&two_d).map_err(|error| error.to_string())?;
    for entry in fs::read_dir(&two_d).map_err(|error| error.to_string())? {
        let entry = entry.map_err(|error| error.to_string())?;
        if !entry
            .file_type()
            .map_err(|error| error.to_string())?
            .is_dir()
        {
            continue;
        }
        let directory = entry.path();
        if !directory.join("config.json").is_file() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        found.push(ModelEntry {
            id: format!("2d:{name}"),
            name,
            kind: "2d".into(),
            path: directory.to_string_lossy().into_owned(),
        });
    }
    let three_d = root.join("3d");
    fs::create_dir_all(&three_d).map_err(|error| error.to_string())?;
    for entry in fs::read_dir(&three_d).map_err(|error| error.to_string())? {
        let entry = entry.map_err(|error| error.to_string())?;
        let path = entry.path();
        if path
            .extension()
            .and_then(|extension| extension.to_str())
            .is_some_and(|extension| extension.eq_ignore_ascii_case("vrm"))
        {
            let name = path
                .file_stem()
                .and_then(|value| value.to_str())
                .unwrap_or("VRM model")
                .to_string();
            found.push(ModelEntry {
                id: format!("3d:{name}"),
                name,
                kind: "3d".into(),
                path: path.to_string_lossy().into_owned(),
            });
        }
    }
    found.sort_by(|left, right| left.kind.cmp(&right.kind).then(left.name.cmp(&right.name)));
    found.sort_by_key(|entry| (entry.id != "default") as u8);
    Ok(found)
}

pub fn load_pack(root: &Path, model_id: &str) -> Result<Option<ModelPack>, String> {
    let Some(name) = model_id.strip_prefix("2d:") else {
        return Ok(None);
    };
    if name.is_empty()
        || name
            .chars()
            .any(|character| matches!(character, '/' | '\\' | ':'))
        || name == "."
        || name == ".."
    {
        return Err("Invalid model name".into());
    }
    let directory: PathBuf = root.join("2d").join(name);
    let config: ModelPack = serde_json::from_slice(
        &fs::read(directory.join("config.json")).map_err(|error| error.to_string())?,
    )
    .map_err(|error| format!("Invalid model config: {error}"))?;
    let resolve = |filename: Option<String>| -> Result<Option<String>, String> {
        filename
            .map(|file| image_data_url(&directory, &file))
            .transpose()
    };
    Ok(Some(ModelPack {
        name: config.name,
        idle: resolve(config.idle)?,
        blink: resolve(config.blink)?,
        talk: resolve(config.talk)?,
        blink_talk: resolve(config.blink_talk)?,
        angry: resolve(config.angry)?,
        happy: resolve(config.happy)?,
        excited: resolve(config.excited)?,
        blush: resolve(config.blush)?,
        sad: resolve(config.sad)?,
        encouraging: resolve(config.encouraging)?,
        surprised: resolve(config.surprised)?,
        wink: resolve(config.wink)?,
        pout: resolve(config.pout)?,
        sleepy: resolve(config.sleepy)?,
        thinking: resolve(config.thinking)?,
        calm: resolve(config.calm)?,
        body: resolve(config.body)?,
        hair: resolve(config.hair)?,
        eyes: resolve(config.eyes)?,
        mouth: resolve(config.mouth)?,
        blush_overlay: resolve(config.blush_overlay)?,
    }))
}

pub fn save_2d_pack(root: &Path, input: Upload2DPackInput) -> Result<ModelEntry, String> {
    let folder = sanitize_model_name(&input.name)?;
    let directory = root.join("2d").join(&folder);
    fs::create_dir_all(&directory).map_err(|error| error.to_string())?;

    let write_png = |filename: &str, data: &str| -> Result<(), String> {
        let bytes = decode_data_or_base64(data)?;
        if bytes.len() < 8 || &bytes[..8] != b"\x89PNG\r\n\x1a\n" {
            return Err(format!("{filename} must be a valid PNG image"));
        }
        fs::write(directory.join(filename), bytes)
            .map_err(|error| format!("Could not save {filename}: {error}"))
    };

    write_png("idle.png", &input.idle_base64)?;
    write_png("blink.png", &input.blink_base64)?;
    write_png("talk.png", &input.talk_base64)?;
    write_png("blink_talk.png", &input.blink_talk_base64)?;

    let write_opt = |filename: &str, opt: Option<&str>| -> Result<Option<String>, String> {
        match opt {
            Some(data) if !data.trim().is_empty() => {
                write_png(filename, data)?;
                Ok(Some(filename.to_string()))
            }
            _ => Ok(None),
        }
    };

    let angry_file = write_opt("angry.png", input.angry_base64.as_deref())?;
    let excited_file = write_opt("excited.png", input.excited_base64.as_deref())?;
    let blush_file = write_opt("blush.png", input.blush_base64.as_deref())?;
    let surprised_file = write_opt("surprised.png", input.surprised_base64.as_deref())?;
    let wink_file = write_opt("wink.png", input.wink_base64.as_deref())?;
    let pout_file = write_opt("pout.png", input.pout_base64.as_deref())?;
    let sleepy_file = write_opt("sleepy.png", input.sleepy_base64.as_deref())?;

    let config = ModelPack {
        name: folder.clone(),
        idle: Some("idle.png".into()),
        blink: Some("blink.png".into()),
        talk: Some("talk.png".into()),
        blink_talk: Some("blink_talk.png".into()),
        angry: angry_file,
        excited: excited_file,
        blush: blush_file,
        surprised: surprised_file,
        wink: wink_file,
        pout: pout_file,
        sleepy: sleepy_file,
        ..ModelPack::default()
    };
    let json = serde_json::to_vec_pretty(&config).map_err(|error| error.to_string())?;
    fs::write(directory.join("config.json"), json)
        .map_err(|error| format!("Could not save config.json: {error}"))?;

    Ok(ModelEntry {
        id: format!("2d:{folder}"),
        name: folder,
        kind: "2d".into(),
        path: directory.to_string_lossy().into_owned(),
    })
}

pub fn save_vrm_model(root: &Path, name: &str, vrm_base64: &str) -> Result<ModelEntry, String> {
    let stem = sanitize_model_name(name)?;
    let three_d = root.join("3d");
    fs::create_dir_all(&three_d).map_err(|error| error.to_string())?;
    let bytes = decode_data_or_base64(vrm_base64)?;
    if bytes.is_empty() {
        return Err("The uploaded VRM file is empty".into());
    }
    let path = three_d.join(format!("{stem}.vrm"));
    fs::write(&path, bytes).map_err(|error| format!("Could not save VRM model: {error}"))?;
    Ok(ModelEntry {
        id: format!("3d:{stem}"),
        name: stem,
        kind: "3d".into(),
        path: path.to_string_lossy().into_owned(),
    })
}
