use recovery_core::DownloadVariant;
use url::Url;

pub trait BeatmapDownloadProvider: Send + Sync {
    fn id(&self) -> &str;
    fn display_name(&self) -> &str;
    fn supports_no_video(&self) -> bool;
    fn supports_byte_range_resume(&self) -> bool;
    fn build_download_url(&self, set_id: i32, variant: DownloadVariant) -> Result<Url, String>;
}

#[derive(Debug, Clone, Default)]
pub struct MinoDownloadProvider;

impl BeatmapDownloadProvider for MinoDownloadProvider {
    fn id(&self) -> &str {
        "mino"
    }

    fn display_name(&self) -> &str {
        "Mino (catboy.best)"
    }

    fn supports_no_video(&self) -> bool {
        true
    }

    fn supports_byte_range_resume(&self) -> bool {
        true
    }

    fn build_download_url(&self, set_id: i32, variant: DownloadVariant) -> Result<Url, String> {
        if set_id <= 0 {
            return Err("Invalid beatmap set ID.".to_string());
        }
        let suffix = if variant == DownloadVariant::NoVideo { "n" } else { "" };
        Url::parse(&format!("https://catboy.best/d/{set_id}{suffix}"))
            .map_err(|e| format!("Invalid Mino URL: {e}"))
    }
}

#[derive(Debug, Clone)]
pub struct CustomUrlDownloadProvider {
    full_template: String,
    no_video_template: Option<String>,
    display_name: String,
}

impl CustomUrlDownloadProvider {
    pub fn new(
        full_template: &str,
        no_video_template: Option<&str>,
        display_name: Option<&str>,
    ) -> Result<Self, String> {
        let full = full_template.trim();
        if full.is_empty() || !full.contains("{id}") {
            return Err("Custom mirror URL template must contain '{id}'.".to_string());
        }
        let sample = validate_https_template(full)?;

        let no_video = match no_video_template.map(str::trim).filter(|s| !s.is_empty()) {
            Some(nv) => {
                if !nv.contains("{id}") {
                    return Err("Custom No Video URL template must contain '{id}'.".to_string());
                }
                validate_https_template(nv)?;
                Some(nv.to_string())
            }
            None => None,
        };

        let host = sample.host_str().unwrap_or("custom");
        let name = display_name
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(String::from)
            .unwrap_or_else(|| format!("Custom ({host})"));

        Ok(Self {
            full_template: full.to_string(),
            no_video_template: no_video,
            display_name: name,
        })
    }
}

fn validate_https_template(template: &str) -> Result<Url, String> {
    let sample = template.replace("{id}", "1");
    let url = Url::parse(&sample)
        .map_err(|_| "Custom download URL template must be a valid HTTPS URL.".to_string())?;
    if !url.scheme().eq_ignore_ascii_case("https") {
        return Err("Custom download URL template must use HTTPS.".to_string());
    }
    Ok(url)
}

impl BeatmapDownloadProvider for CustomUrlDownloadProvider {
    fn id(&self) -> &str {
        "custom"
    }

    fn display_name(&self) -> &str {
        &self.display_name
    }

    fn supports_no_video(&self) -> bool {
        self.no_video_template.is_some()
    }

    fn supports_byte_range_resume(&self) -> bool {
        true
    }

    fn build_download_url(&self, set_id: i32, variant: DownloadVariant) -> Result<Url, String> {
        if set_id <= 0 {
            return Err("Invalid beatmap set ID.".to_string());
        }
        let tpl = match variant {
            DownloadVariant::Full => self.full_template.as_str(),
            DownloadVariant::NoVideo => self
                .no_video_template
                .as_deref()
                .ok_or_else(|| format!("{} does not have a No Video URL template configured.", self.display_name))?,
        };
        let url = Url::parse(&tpl.replace("{id}", &set_id.to_string()))
            .map_err(|e| format!("Invalid mirror URL: {e}"))?;
        if !url.scheme().eq_ignore_ascii_case("https") {
            return Err("Download provider URL must use HTTPS.".to_string());
        }
        Ok(url)
    }
}
