use crate::services::retry_after_ms_from_header;
use reqwest::header::HeaderValue;

fn header(value: &str) -> Option<HeaderValue> {
    Some(HeaderValue::from_str(value).unwrap())
}

#[test]
fn retry_after_accepts_delta_seconds() {
    assert_eq!(retry_after_ms_from_header(header("1").as_ref()), Some(1000));
    assert_eq!(
        retry_after_ms_from_header(header(" 7 ").as_ref()),
        Some(7000)
    );
    assert_eq!(retry_after_ms_from_header(header("0").as_ref()), Some(0));
}

#[test]
fn retry_after_accepts_http_dates() {
    let in_two_secs = chrono::Utc::now() + chrono::Duration::seconds(2);
    // RFC 9110 prefers IMF-fixdate, which is what proxies send.
    let http_date = in_two_secs.format("%a, %d %b %Y %H:%M:%S GMT").to_string();
    let parsed = retry_after_ms_from_header(header(&http_date).as_ref()).unwrap();
    // HTTP-dates carry whole seconds only, so up to 999ms are lost to truncation.
    assert!(
        (1000..=2000).contains(&parsed),
        "expected ~2000ms, got {parsed}"
    );

    let past = chrono::Utc::now() - chrono::Duration::seconds(5);
    let past_date = past.format("%a, %d %b %Y %H:%M:%S GMT").to_string();
    assert_eq!(
        retry_after_ms_from_header(header(&past_date).as_ref()),
        Some(0)
    );
}

#[test]
fn retry_after_ignores_missing_or_garbage_values() {
    assert_eq!(retry_after_ms_from_header(None), None);
    assert_eq!(retry_after_ms_from_header(header("").as_ref()), None);
    assert_eq!(retry_after_ms_from_header(header("soon").as_ref()), None);
    assert_eq!(
        retry_after_ms_from_header(header("-3").as_ref()),
        None,
        "negative deltas are invalid, not a zero wait"
    );
}
