//! Average-linkage agglomerative clustering on cosine similarity, down to `k` groups.

/// `data` holds `n` vectors of `dim` numbers. The groups are numbered from 1 in order of first appearance.
pub fn average_linkage(data: &[f64], dim: usize, k: usize) -> Vec<i32> {
    let n = data.len() / dim.max(1);
    let unit: Vec<f64> = data
        .chunks_exact(dim.max(1))
        .flat_map(|v| {
            let norm = v.iter().map(|x| x * x).sum::<f64>().sqrt() + 1e-9;
            v.iter().map(move |x| x / norm)
        })
        .collect();
    // sum[i*n+j]: similarity summed over every pair between group i and group j, so a merge is one addition per group
    let mut sum = vec![0.0; n * n];
    for i in 0..n {
        for j in i..n {
            let s: f64 = unit[i * dim..(i + 1) * dim].iter().zip(&unit[j * dim..(j + 1) * dim]).map(|(a, b)| a * b).sum();
            sum[i * n + j] = s;
            sum[j * n + i] = s;
        }
    }
    let mut size = vec![1usize; n];
    let mut alive: Vec<usize> = (0..n).collect();
    let mut owner: Vec<usize> = (0..n).collect();
    while alive.len() > k.max(1) {
        // the closest pair; on a tie the later one
        let mut best = (f64::NEG_INFINITY, 0, 1);
        for (x, &i) in alive.iter().enumerate() {
            for (y, &j) in alive.iter().enumerate().skip(x + 1) {
                let mean = sum[i * n + j] / (size[i] * size[j]) as f64;
                if mean >= best.0 {
                    best = (mean, x, y);
                }
            }
        }
        let (i, j) = (alive[best.1], alive[best.2]);
        for &other in &alive {
            sum[i * n + other] += sum[j * n + other];
            sum[other * n + i] = sum[i * n + other];
        }
        size[i] += size[j];
        owner.iter_mut().filter(|o| **o == j).for_each(|o| *o = i);
        alive.remove(best.2);
    }
    let mut seen = Vec::new();
    owner
        .iter()
        .map(|o| {
            let at = seen.iter().position(|s| s == o).unwrap_or_else(|| {
                seen.push(*o);
                seen.len() - 1
            });
            at as i32 + 1
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn like_voices_end_up_together_numbered_as_they_appear() {
        let (a, b, c) = ([1., 0., 0.], [0., 1., 0.], [0., 0., 1.]);
        assert_eq!(average_linkage(&[b, a, b, c, a].concat(), 3, 3), [1, 2, 1, 3, 2]);
        assert_eq!(average_linkage(&a, 3, 3), [1]);
        assert!(average_linkage(&[], 3, 2).is_empty());
    }
}
