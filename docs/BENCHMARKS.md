# Benchmarks

Success test E in [GOALS.md](GOALS.md): for each corpus page, the time
to print its text (the median of 5 runs) and the peak memory (RSS),
for Termantula's `--dump` and `--extract` and for two other extraction
tools on the same saved page. Each runs as its own process, so the
times include starting it; network access is cut. Written by
`scripts/bench.py` (see it for how); a change that makes a number
more than 20% worse needs a reason.

Measured 2026-12-26 on Intel(R) Xeon(R) Processor @ 2.30GHz, 4 CPUs, Linux 6.18.44-fc-v5705.

| Page | dump | extract | trafilatura | readability |
| --- | ---: | ---: | ---: | ---: |
| docs-rs-serde | 21 ms, 20 MiB | 24 ms, 20 MiB | 167 ms, 39 MiB | 646 ms, 143 MiB |
| github-ripgrep-readme | 19 ms, 18 MiB | 11 ms, 16 MiB | 180 ms, 39 MiB | 519 ms, 128 MiB |
| mdn-details | 117 ms, 41 MiB | 207 ms, 42 MiB | 174 ms, 41 MiB | 792 ms, 156 MiB |
| python-json | 44 ms, 25 MiB | 26 ms, 21 MiB | 219 ms, 43 MiB | 744 ms, 144 MiB |
| readthedocs-config | 61 ms, 35 MiB | 48 ms, 28 MiB | 223 ms, 44 MiB | 854 ms, 154 MiB |
| rfc9309-robots | 16 ms, 16 MiB | 11 ms, 16 MiB | 187 ms, 40 MiB | 558 ms, 141 MiB |
| rust-blog-release | 22 ms, 19 MiB | 16 ms, 18 MiB | 177 ms, 40 MiB | 593 ms, 136 MiB |
| rust-book-ownership | 19 ms, 18 MiB | 9 ms, 16 MiB | 171 ms, 40 MiB | 584 ms, 132 MiB |
| twir-681 | 21 ms, 18 MiB | 20 ms, 18 MiB | 182 ms, 41 MiB | 597 ms, 136 MiB |
| urlo-release-ub | 202 ms, 101 MiB | 283 ms, 101 MiB | 184 ms, 50 MiB | 1006 ms, 185 MiB |
| wikipedia-tarantula | 82 ms, 38 MiB | 59 ms, 32 MiB | 282 ms, 51 MiB | 950 ms, 163 MiB |
