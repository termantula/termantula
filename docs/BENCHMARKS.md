# Benchmarks

Success test E in [GOALS.md](GOALS.md): for each corpus page, the time until
its text is on screen in the viewer (80x24) or printed (the median of 5
runs), and the peak memory (RSS), for Termantula and for two other
extraction tools on the same saved page. Each runs as its own process, so
the times include starting it; network access is cut. Written by
`scripts/bench.py` (see it for how); a change that makes a number more than
20% worse needs a reason. On a shared machine, such as a cloud session's,
runs vary by 20-40%: compare a change with a run made just before it on the
same machine, not with this table.

Measured 2026-12-26 on Intel(R) Xeon(R) Processor @ 2.10GHz, 4 CPUs, Linux
6.18.44-fc-v5705.

| Page | viewer | dump | extract | trafilatura | readability |
| --- | ---: | ---: | ---: | ---: | ---: |
| docs-rs-serde | 53 ms, 33 MiB | 33 ms, 20 MiB | 27 ms, 20 MiB | 251 ms, 39 MiB | 893 ms, 143 MiB |
| github-ripgrep-readme | 44 ms, 25 MiB | 24 ms, 18 MiB | 14 ms, 17 MiB | 216 ms, 39 MiB | 703 ms, 127 MiB |
| mdn-details | 90 ms, 26 MiB | 87 ms, 20 MiB | 159 ms, 21 MiB | 304 ms, 41 MiB | 1038 ms, 156 MiB |
| python-json | 76 ms, 36 MiB | 59 ms, 24 MiB | 32 ms, 21 MiB | 287 ms, 43 MiB | 964 ms, 144 MiB |
| readthedocs-config | 95 ms, 51 MiB | 73 ms, 35 MiB | 60 ms, 28 MiB | 287 ms, 44 MiB | 1170 ms, 159 MiB |
| rfc9309-robots | 48 ms, 22 MiB | 24 ms, 19 MiB | 18 ms, 19 MiB | 319 ms, 40 MiB | 851 ms, 132 MiB |
| rust-blog-release | 65 ms, 28 MiB | 39 ms, 19 MiB | 29 ms, 19 MiB | 225 ms, 40 MiB | 802 ms, 136 MiB |
| rust-book-ownership | 41 ms, 25 MiB | 34 ms, 19 MiB | 14 ms, 19 MiB | 302 ms, 40 MiB | 825 ms, 132 MiB |
| twir-681 | 71 ms, 27 MiB | 34 ms, 20 MiB | 27 ms, 20 MiB | 328 ms, 41 MiB | 842 ms, 136 MiB |
| urlo-release-ub | 272 ms, 108 MiB | 158 ms, 58 MiB | 227 ms, 58 MiB | 265 ms, 50 MiB | 1611 ms, 185 MiB |
| wikipedia-tarantula | 227 ms, 72 MiB | 151 ms, 38 MiB | 106 ms, 31 MiB | 532 ms, 51 MiB | 1343 ms, 164 MiB |
