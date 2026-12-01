//! A recognition model's answer to text: at each step the likeliest character; repeats and blanks (index 0) fall.

/// The dictionary as the model counts it: blank, the file's characters one a line, then the space.
pub fn dictionary(file: &str) -> Vec<String> {
    let mut d = vec![String::new()];
    d.extend(file.trim_end_matches(['\n', '\r']).split('\n').map(|l| l.trim_end_matches('\r').to_string()));
    d.push(" ".into());
    d
}

/// `probs`: `steps` rows of `classes`. -> the text and how sure, the mean of its characters' probabilities.
pub fn decode(probs: &[f32], steps: usize, classes: usize, dict: &[String]) -> (String, f32) {
    let (mut text, mut sum, mut n, mut last) = (String::new(), 0.0f32, 0u32, 0usize);
    for t in 0..steps {
        let row = &probs[t * classes..(t + 1) * classes];
        let (k, p) = row.iter().enumerate().fold((0, f32::MIN), |b, (i, &v)| if v > b.1 { (i, v) } else { b });
        if k != 0 && k != last && k < dict.len() {
            text.push_str(&dict[k]);
            sum += p;
            n += 1;
        }
        last = k;
    }
    (text, if n > 0 { sum / n as f32 } else { 0.0 })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repeats_and_blanks_fall() {
        let dict = dictionary("A\nB\n");
        assert_eq!(dict, vec!["", "A", "B", " "]);
        // A A _ A B(space) -> "AA "... steps: A, A, blank, A, space
        let p = [0.0, 0.9, 0.1, 0.0, 0.0, 0.8, 0.2, 0.0, 1.0, 0.0, 0.0, 0.0, 0.1, 0.9, 0.0, 0.0, 0.0, 0.0, 0.1, 0.9];
        let (t, sure) = decode(&p, 5, 4, &dict);
        assert_eq!(t, "AA ");
        assert!((sure - 0.9).abs() < 1e-6);
    }
}
