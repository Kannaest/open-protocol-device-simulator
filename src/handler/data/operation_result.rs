//! MID 1201/1202 revision 1: OP R2.8 tables 93/94 plus MT Focus PID definitions.
//! Values here describe the simulator's single tool, not physical tool telemetry.
use super::TighteningResult;
use crate::protocol::Response;
use crate::protocol::revision::ProtocolSampleData;

fn bounded_text(value: &str, max_bytes: usize) -> &str {
    let mut end = value.len().min(max_bytes);
    while !value.is_char_boundary(end) { end -= 1; }
    &value[..end]
}

/// MT scientific float type 90, C printf("%012.3e") equivalent.
pub fn scientific(value: f64) -> String {
    let formatted = format!("{:.3e}", value.abs());
    let (mantissa, exponent) = formatted.split_once('e').expect("scientific exponent");
    let exponent: i32 = exponent.parse().expect("numeric exponent");
    let magnitude = format!("{mantissa}e{exponent:+03}");
    if value.is_sign_negative() { format!("-{:0>11}", magnitude) }
    else { format!("{:0>12}", magnitude) }
}

/// PID(5), value length in bytes(3), type(2), unit(3), step(4), value.
fn pid(id: u32, kind: u8, unit: u16, value: impl AsRef<str>) -> String {
    let value = value.as_ref();
    format!("{id:05}{:03}{kind:02}{unit:03}0000{value}", value.len())
}

fn status(ok: bool, value: f64, minimum: f64, maximum: f64) -> &'static str {
    if ok { "1" } else if value < minimum { "2" } else if value > maximum { "3" } else { "0" }
}

pub fn messages(result: &TighteningResult, samples: &ProtocolSampleData) -> Result<[Response; 2], String> {
    let values = [result.torque, result.angle, result.torque_min, result.torque_max, result.angle_min, result.angle_max];
    if values.iter().any(|value| !value.is_finite()) || result.batch_size > 999 || result.batch_counter > 999 || result.job_id > 99999 {
        return Err("Result cannot be represented by the MT Focus PID widths".into());
    }
    if result.timestamp.len() != 19 { return Err("Result timestamp must be 19 bytes".into()); }
    let id = result.tightening_id.unwrap_or(0);
    let ok = u8::from(result.tightening_status);
    let torque_status = status(result.torque_status, result.torque, result.torque_min, result.torque_max);
    let angle_status = status(result.angle_status, result.angle, result.angle_min, result.angle_max);
    let mut fields = vec![
        pid(30200, 2, 0, format!("{id:011}")),
        pid(30201, 2, 0, "1"),
        pid(30202, 2, 0, if result.tightening_status { "1" } else { "3" }),
        pid(30203, 5, 0, &result.timestamp),
        pid(30207, 4, 0, bounded_text(&samples.controller_serial_number, 12)),
        pid(30208, 4, 0, bounded_text(&result.controller_name, 90)),
        pid(30214, 4, 0, bounded_text(&samples.tool_serial_number, 12)),
        pid(30216, 2, 0, format!("{:011}", result.pset_id)),
        pid(30221, 2, 0, format!("{:05}", result.job_id)),
        pid(30228, 2, 0, format!("{:03}", result.batch_size)),
        pid(30229, 2, 0, format!("{:03}", result.batch_counter)),
        pid(30234, 2, 0, angle_status),
        pid(30236, 2, 0, "1"), // final torque is peak torque in this simulation
        pid(30239, 2, 0, "3"), // tightening angle
        pid(30241, 2, 0, torque_status),
        pid(30242, 2, 0, angle_status),
    ];
    // The simulator's input/API uses Nm. MT default unit 090 is mNm, so
    // conversion must happen before encoding, not just changing the unit tag.
    for (id, unit, value) in [
        (30230, 90, result.torque * 1000.0),
        (30231, 50, result.angle),
        (30237, 90, result.torque * 1000.0),
        (30238, 50, result.angle),
        (30255, 90, result.torque_max * 1000.0),
        (30256, 90, result.torque_min * 1000.0),
        (30257, 50, result.angle_max),
        (30258, 50, result.angle_min),
    ] {
        if !value.is_finite() { return Err("Scaled result is not finite".into()); }
        let value = scientific(value);
        if value.len() != 12 { return Err("Scientific value exceeds 12 bytes".into()); }
        fields.push(pid(id, 90, unit, value));
    }
    if let Some(vin) = &result.vin_number {
        fields.push(pid(30244, 4, 0, format!("{:<48}", "VIN")));
        fields.push(pid(30245, 4, 0, bounded_text(vin, 100)));
    }
    // This subset retains one latest result in memory; both database bounds
    // therefore identify that result. Timestamps are Unix seconds in these PIDs.
    let unix_time = chrono::NaiveDateTime::parse_from_str(&result.timestamp, "%Y-%m-%d:%H:%M:%S")
        .map_err(|error| error.to_string())?
        .and_local_timezone(chrono::Local).earliest()
        .ok_or("Invalid local result time")?.timestamp();
    let bounds = [pid(50, 2, 0, format!("{id:010}")), pid(51, 2, 0, format!("{id:010}")),
        pid(52, 2, 0, format!("{unix_time:010}")), pid(53, 2, 0, format!("{unix_time:010}"))].concat();
    let overall = format!("002001{id:010}{}{ok}000010001{ok}004{bounds}", result.timestamp);
    let object = format!("002002{id:010}0001{:03}{}", fields.len(), fields.concat());
    Ok([Response::new(1201, 1, overall.into_bytes()), Response::new(1202, 1, object.into_bytes())])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scientific_float_has_c_style_width_and_exponent() {
        assert_eq!(scientific(1234.0), "0001.234e+03");
        assert_eq!(scientific(-0.25), "-002.500e-01");
        assert_eq!(scientific(0.0).len(), 12);
    }

    #[test]
    fn variable_field_length_is_utf8_bytes() {
        assert!(pid(30208, 4, 0, "Mäe").starts_with("30208004040000000"));
        assert_eq!(bounded_text("abä", 3), "ab");
    }

    #[test]
    fn operation_result_pair_and_torque_units() {
        let result = TighteningResult::example();
        let pair = messages(&result, &ProtocolSampleData::default()).unwrap();
        assert_eq!(pair[0].data.len(), 157);
        assert_eq!(&pair[0].data[..16], b"0020010000012345");
        assert_eq!(&pair[1].data[..20], b"00200200000123450001");
        let data = String::from_utf8(pair[1].data.clone()).unwrap();
        assert!(data.contains("302300129009000000001.230e+04"));
    }
}
