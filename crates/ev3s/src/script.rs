//! Scripted simulator inputs: `t=1.0 touch1=1 center=1 motorB=120 holdB=1 reflect3=40`.

#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    Touch(u8, bool),
    /// firmware button name: up, center, down, right, left, back
    Button(String, bool),
    /// set a motor's position (degrees), port 0..3
    MotorPos(u8, f64),
    /// hold (true) / release a motor by hand, port 0..3
    Hold(u8, bool),
    /// sensor value for (port 1..4, sensor kind, mode)
    Sensor { port: u8, kind: SensorKindName, mode: u8, value: f32 },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SensorKindName {
    Color,
    Ultrasonic,
    Gyro,
    Infrared,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Event {
    pub t: f64,
    pub actions: Vec<Action>,
}

fn port_suffix(key: &str, prefix: &str) -> Option<String> {
    key.strip_prefix(prefix).map(|s| s.to_string())
}

fn motor_index(s: &str) -> Option<u8> {
    match s.to_ascii_uppercase().as_str() {
        "A" => Some(0),
        "B" => Some(1),
        "C" => Some(2),
        "D" => Some(3),
        _ => None,
    }
}

fn sensor_port(s: &str) -> Option<u8> {
    s.parse::<u8>().ok().filter(|p| (1..=4).contains(p))
}

/// Parses one event (`t=...` plus assignments separated by spaces or commas).
pub fn parse_event(s: &str) -> Result<Event, String> {
    let mut t = None;
    let mut actions = vec![];
    for item in s.split(|c: char| c.is_whitespace() || c == ',').filter(|x| !x.is_empty()) {
        let (k, v) = item.split_once('=').ok_or_else(|| format!("expected key=value, got '{item}'"))?;
        let k = k.to_ascii_lowercase();
        let num: f64 = v.parse().map_err(|_| format!("bad number '{v}' in '{item}'"))?;
        let on = num != 0.0;
        let a = if k == "t" {
            t = Some(num);
            continue;
        } else if let Some(p) = port_suffix(&k, "touch") {
            Action::Touch(sensor_port(&p).ok_or(format!("bad port in '{item}'"))?, on)
        } else if ["up", "center", "enter", "down", "right", "left", "back"].contains(&k.as_str()) {
            Action::Button(if k == "enter" { "center".into() } else { k.clone() }, on)
        } else if let Some(p) = port_suffix(&k, "motor") {
            Action::MotorPos(motor_index(&p).ok_or(format!("bad motor in '{item}'"))?, num)
        } else if let Some(p) = port_suffix(&k, "hold") {
            Action::Hold(motor_index(&p).ok_or(format!("bad motor in '{item}'"))?, on)
        } else {
            let table: [(&str, SensorKindName, u8); 8] = [
                ("reflect", SensorKindName::Color, 0),
                ("ambient", SensorKindName::Color, 1),
                ("color", SensorKindName::Color, 2),
                ("us", SensorKindName::Ultrasonic, 0),
                ("gyro", SensorKindName::Gyro, 0),
                ("gyrorate", SensorKindName::Gyro, 1),
                ("ir", SensorKindName::Infrared, 0),
                ("inches", SensorKindName::Ultrasonic, 1),
            ];
            // longest prefix first (gyrorate before gyro)
            let mut found = None;
            let mut best = 0;
            for (pre, kind, mode) in table {
                if let Some(p) = port_suffix(&k, pre) {
                    if pre.len() > best {
                        if let Some(port) = sensor_port(&p) {
                            found = Some(Action::Sensor { port, kind, mode, value: num as f32 });
                            best = pre.len();
                        }
                    }
                }
            }
            found.ok_or_else(|| format!("unknown input '{k}'"))?
        };
        actions.push(a);
    }
    Ok(Event { t: t.ok_or_else(|| format!("missing t= in '{s}'"))?, actions })
}

/// Parses many events (one per string, or one per non-empty line of a script file; `#` comments).
pub fn parse_events<'a>(items: impl IntoIterator<Item = &'a str>) -> Result<Vec<Event>, String> {
    let mut out = vec![];
    for it in items {
        for line in it.lines() {
            let line = line.split('#').next().unwrap_or("").trim();
            if line.is_empty() {
                continue;
            }
            out.push(parse_event(line)?);
        }
    }
    out.sort_by(|a, b| a.t.partial_cmp(&b.t).unwrap_or(std::cmp::Ordering::Equal));
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn parses_events() {
        let e = parse_event("t=1.5 touch1=1 center=1 motorB=120 holdC=1 reflect3=40 gyrorate2=-5 us4=25").unwrap();
        assert_eq!(e.t, 1.5);
        assert_eq!(
            e.actions,
            vec![
                Action::Touch(1, true),
                Action::Button("center".into(), true),
                Action::MotorPos(1, 120.0),
                Action::Hold(2, true),
                Action::Sensor { port: 3, kind: SensorKindName::Color, mode: 0, value: 40.0 },
                Action::Sensor { port: 2, kind: SensorKindName::Gyro, mode: 1, value: -5.0 },
                Action::Sensor { port: 4, kind: SensorKindName::Ultrasonic, mode: 0, value: 25.0 },
            ]
        );
        assert!(parse_event("touch1=1").is_err());
        assert!(parse_event("t=1 touch9=1").is_err());
        assert!(parse_event("t=1 foo=1").is_err());
        let all = parse_events(["t=2 center=0\n# c\nt=1 center=1"]).unwrap();
        assert_eq!(all[0].t, 1.0);
    }
}
