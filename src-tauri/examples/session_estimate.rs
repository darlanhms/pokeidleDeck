//! Offline estimate for reaching an XP or gold target from a known hourly rate.
use std::env;
use std::process::ExitCode;

fn minutes_to_target(current: f64, target: f64, hourly: f64) -> Result<u64, &'static str> {
    if ![current, target, hourly]
        .iter()
        .all(|v| v.is_finite() && *v >= 0.0)
    {
        return Err("Os valores devem ser números finitos e não negativos.");
    }
    if target <= current {
        return Ok(0);
    }
    if hourly == 0.0 {
        return Err("A taxa por hora deve ser maior que zero.");
    }
    let minutes = ((target - current) / hourly * 60.0).ceil();
    if !minutes.is_finite() || minutes >= u64::MAX as f64 {
        return Err("A estimativa excede o limite suportado.");
    }
    Ok(minutes as u64)
}

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    if args.len() != 3 {
        eprintln!("Uso: session_estimate ATUAL META TAXA_POR_HORA");
        return ExitCode::FAILURE;
    }
    let values: Result<Vec<f64>, _> = args.iter().map(|s| s.parse::<f64>()).collect();
    let Ok(values) = values else {
        eprintln!("Informe números usando ponto como separador decimal.");
        return ExitCode::FAILURE;
    };
    match minutes_to_target(values[0], values[1], values[2]) {
        Ok(minutes) => {
            println!("Tempo estimado: {} h e {} min", minutes / 60, minutes % 60);
            ExitCode::SUCCESS
        }
        Err(message) => {
            eprintln!("{message}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::minutes_to_target;

    #[test]
    fn estimates_and_rounds_up() {
        assert_eq!(minutes_to_target(100.0, 400.0, 200.0), Ok(90));
        assert_eq!(minutes_to_target(0.0, 1.0, 100.0), Ok(1));
        assert_eq!(minutes_to_target(10.0, 5.0, 0.0), Ok(0));
    }

    #[test]
    fn rejects_invalid_values() {
        assert!(minutes_to_target(0.0, 1.0, 0.0).is_err());
        assert!(minutes_to_target(-1.0, 1.0, 1.0).is_err());
        assert!(minutes_to_target(f64::NAN, 1.0, 1.0).is_err());
        assert!(minutes_to_target(0.0, f64::INFINITY, 1.0).is_err());
        assert!(minutes_to_target(0.0, f64::MAX, f64::MIN_POSITIVE).is_err());
    }
}

