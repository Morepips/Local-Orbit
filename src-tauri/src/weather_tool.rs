use reqwest::{redirect::Policy, Client};
use serde_json::{json, Value};
use std::time::Duration;
use url::Url;

const MAX_BYTES: usize = 64 * 1024;

fn code_text(code: i64) -> &'static str {
    match code {
        0 => "Clear sky",
        1 => "Mainly clear",
        2 => "Partly cloudy",
        3 => "Overcast",
        45 | 48 => "Fog",
        51 | 53 | 55 => "Drizzle",
        56 | 57 => "Freezing drizzle",
        61 | 63 | 65 => "Rain",
        66 | 67 => "Freezing rain",
        71 | 73 | 75 | 77 => "Snow",
        80..=82 => "Rain showers",
        85 | 86 => "Snow showers",
        95 => "Thunderstorm",
        96 | 99 => "Thunderstorm with hail",
        _ => "Unknown",
    }
}

async fn get_json(client: &Client, url: Url) -> Result<Value, String> {
    let mut response = client.get(url).send().await.map_err(|_| "Could not reach the weather service.")?;
    if !response.status().is_success() {
        return Err(format!("The weather service returned HTTP {}.", response.status().as_u16()));
    }
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| "The weather response was interrupted.")? {
        if body.len() + chunk.len() > MAX_BYTES {
            return Err("The weather response was too large.".to_string());
        }
        body.extend_from_slice(&chunk);
    }
    serde_json::from_slice(&body).map_err(|_| "The weather service sent an unreadable response.".to_string())
}

async fn fetch(place: String, fahrenheit: bool) -> Result<String, String> {
    let (temp_unit, wind_unit) = if fahrenheit { ("fahrenheit", "mph") } else { ("celsius", "kmh") };
    let client = Client::builder()
        .user_agent(concat!("Orbit/", env!("CARGO_PKG_VERSION"), " (+https://github.com/Morepips/Local-Orbit)"))
        .redirect(Policy::none())
        .timeout(Duration::from_secs(10))
        .build()
        .map_err(|_| "Could not initialize the weather client.")?;
    let geo_url = Url::parse_with_params(
        "https://geocoding-api.open-meteo.com/v1/search",
        &[("name", place.as_str()), ("count", "1"), ("language", "en"), ("format", "json")],
    ).map_err(|_| "Could not build the place lookup.")?;
    let geo = get_json(&client, geo_url).await?;
    let hit = geo["results"].get(0).ok_or("No place matched that name. Ask the user for a nearby city.")?;
    let lat = hit["latitude"].as_f64().ok_or("The place lookup had no coordinates.")?;
    let lon = hit["longitude"].as_f64().ok_or("The place lookup had no coordinates.")?;
    let label = [hit["name"].as_str(), hit["admin1"].as_str(), hit["country"].as_str()]
        .iter().flatten().copied().collect::<Vec<_>>().join(", ");
    let (lat_s, lon_s) = (lat.to_string(), lon.to_string());
    let forecast_url = Url::parse_with_params(
        "https://api.open-meteo.com/v1/forecast",
        &[
            ("latitude", lat_s.as_str()),
            ("longitude", lon_s.as_str()),
            ("current", "temperature_2m,apparent_temperature,relative_humidity_2m,wind_speed_10m,weather_code"),
            ("daily", "temperature_2m_max,temperature_2m_min,precipitation_probability_max,weather_code"),
            ("temperature_unit", temp_unit),
            ("wind_speed_unit", wind_unit),
            ("timezone", "auto"),
            ("forecast_days", "1"),
        ],
    ).map_err(|_| "Could not build the forecast request.")?;
    let forecast = get_json(&client, forecast_url).await?;
    let (cur, day) = (&forecast["current"], &forecast["daily"]);
    if cur.is_null() {
        return Err("The forecast had no current conditions.".to_string());
    }
    Ok(json!({
        "place": label,
        "local_time": cur["time"],
        "conditions": code_text(cur["weather_code"].as_i64().unwrap_or(-1)),
        "temperature": cur["temperature_2m"],
        "feels_like": cur["apparent_temperature"],
        "humidity_percent": cur["relative_humidity_2m"],
        "wind_speed": cur["wind_speed_10m"],
        "units": { "temperature": forecast["current_units"]["temperature_2m"], "wind": forecast["current_units"]["wind_speed_10m"] },
        "today": {
            "high": day["temperature_2m_max"][0],
            "low": day["temperature_2m_min"][0],
            "rain_chance_percent": day["precipitation_probability_max"][0],
            "conditions": code_text(day["weather_code"][0].as_i64().unwrap_or(-1)),
        },
        "source": "Weather data by Open-Meteo.com (https://open-meteo.com), CC BY 4.0. Model forecast, not an official observation. Include this credit when you show the weather.",
    }).to_string())
}

/// Current weather and today's forecast from Open-Meteo. Only two fixed HTTPS hosts are
/// contacted; the model supplies just a place name, which is URL-encoded, never spliced.
pub fn lookup(place: &str, fahrenheit: bool, check_running: impl Fn() -> Result<(), String>) -> Result<String, String> {
    let place = place.trim().to_string();
    if place.is_empty() || place.chars().count() > 100 || matches!(place.to_lowercase().as_str(), "none" | "null" | "undefined" | "nil" | "n/a" | "unknown" | "here" | "my location" | "current location") {
        return Err("No place name was given. Ask the user which city they mean; do not guess.".into());
    }
    check_running()?;
    let out = std::thread::spawn(move || tauri::async_runtime::block_on(fetch(place, fahrenheit)))
        .join()
        .map_err(|_| "The weather lookup crashed.".to_string())??;
    check_running()?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_map_to_plain_text() {
        assert_eq!(code_text(61), "Rain");
        assert_eq!(code_text(81), "Rain showers");
        assert_eq!(code_text(-1), "Unknown");
    }

    #[test]
    fn rejects_null_like_places() {
        assert!(lookup("None", true, || Ok(())).is_err());
        assert!(lookup("  null ", true, || Ok(())).is_err());
        assert!(lookup("", true, || Ok(())).is_err());
    }

    #[test]
    fn place_is_encoded_not_spliced() {
        let url = Url::parse_with_params("https://geocoding-api.open-meteo.com/v1/search", &[("name", "a&b=c/../x")]).unwrap();
        assert_eq!(url.host_str(), Some("geocoding-api.open-meteo.com"));
        assert_eq!(url.path(), "/v1/search");
        assert_eq!(url.query_pairs().count(), 1);
    }
}