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
| docs-rs-serde | 19 ms, 21 MiB | 21 ms, 20 MiB | 166 ms, 39 MiB | 621 ms, 142 MiB |
| github-ripgrep-readme | 20 ms, 18 MiB | 11 ms, 16 MiB | 178 ms, 39 MiB | 503 ms, 127 MiB |
| mdn-details | 51 ms, 21 MiB | 78 ms, 22 MiB | 172 ms, 41 MiB | 754 ms, 156 MiB |
| python-json | 46 ms, 25 MiB | 26 ms, 22 MiB | 226 ms, 43 MiB | 709 ms, 144 MiB |
| readthedocs-config | 57 ms, 35 MiB | 46 ms, 29 MiB | 225 ms, 44 MiB | 848 ms, 153 MiB |
| rfc9309-robots | 17 ms, 16 MiB | 15 ms, 16 MiB | 184 ms, 40 MiB | 557 ms, 133 MiB |
| rust-blog-release | 22 ms, 19 MiB | 17 ms, 18 MiB | 176 ms, 40 MiB | 599 ms, 136 MiB |
| rust-book-ownership | 19 ms, 19 MiB | 9 ms, 16 MiB | 172 ms, 40 MiB | 581 ms, 132 MiB |
| twir-681 | 21 ms, 19 MiB | 20 ms, 18 MiB | 181 ms, 41 MiB | 578 ms, 136 MiB |
| urlo-release-ub | 117 ms, 58 MiB | 135 ms, 58 MiB | 190 ms, 50 MiB | 1014 ms, 184 MiB |
| wikipedia-tarantula | 82 ms, 39 MiB | 58 ms, 32 MiB | 288 ms, 51 MiB | 1016 ms, 162 MiB |
