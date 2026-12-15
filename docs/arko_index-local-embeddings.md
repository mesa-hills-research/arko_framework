# arko_index local embeddings

Local embeddings keep code on your machine. Dense and hybrid search need no API key
and cost nothing per token. See the
[crate README](../arko_index/README.md#local-models) for an overview.

Enable `local-embed` to run a code embedding model on the CPU in pure Rust.
`dense::local::LocalEmbedder` implements the same `dense::Embedder` trait as Voyage.
Use `local-embed-cuda` or `local-embed-gpu` to run on a [GPU](#gpus).

## Using it

```sh
cargo build --release -p arko_index --features local-embed --example arko_index_cli
CLI=target/release/examples/arko_index_cli
$CLI index2 --embed local ./repo ./index-state        # CodeRankEmbed in int8, the default
$CLI status ./index-state                             # the vectors fill in the background
$CLI search2 --text ./index-state 'where is the input limit applied'
$CLI index2 --embed local:f32 ./repo ./index-state    # the same model in f32
$CLI index2 --embed local:jina-embeddings-v2-base-code ./repo ./index-state
```

Use `--embed local[:NAME][:PRECISION]` to select a model and [precision](#precision).
CPU models use `int8` by default or `f32` on request. As with Voyage, `index2` returns
when lexical search is ready. A background `embed` process loads the model and
computes the vectors.

The first build downloads the model files at the pinned commit into the Hugging Face
cache (`$HF_HOME/hub`, default `~/.cache/huggingface/hub`). Later builds and searches
reuse those files. The index saves the model in `dense.json` as it does for Voyage.
The revision is the commit hash with `+int8` appended for int8:

```json
"embedder": {
  "provider": "local",
  "model": "nomic-ai/CodeRankEmbed",
  "dimensions": 768,
  "input_types": true,
  "revision": "3c4b60807d71f79b43f3c4363786d9493691f8b1+int8"
}
```

The descriptor is the embedding cache key. Vectors for different models, revisions, or
precisions stay separate. Background runs and searches use the precision saved in the
index. The separate `quantization` setting controls how the vectors are stored.

In Rust, use `LocalEmbedder::load(&local::CODE_RANK_EMBED, dir)` for int8 or
`LocalEmbedder::load_with_precision(&local::CODE_RANK_EMBED, dir, Precision::F32)` for
f32. Both check the size and SHA-256 of `config.json`, `tokenizer.json`, and
`model.safetensors` against `LocalModel::files` before loading them from `dir`.

The caller fetches the files. The download code in `examples/support/local.rs` uses
hf-hub and takes about 50 lines. You can copy the file unchanged into a host crate.

## Models

| Model | Parameters | Licence | Prefixes | Pooling | Download |
|---|---|---|---|---|---|
| `nomic-ai/CodeRankEmbed` (default) | 137M | MIT | `Represent this query for searching relevant code: ` before queries | `[CLS]` | 548 MB |
| `jinaai/jina-embeddings-v2-base-code` | 161M | Apache-2.0 | none | mean | 324 MB |

Both models produce 768-dimensional vectors and accept up to 8,192 tokens.
CodeRankEmbed is a code retriever fine-tuned from Arctic-Embed-M-Long on 21M code
pairs (CoRNStack). Its model card reports the following scores:

| Model | CodeSearchNet MRR | CoIR NDCG@10 |
|---|---|---|
| CodeRankEmbed | 77.9 | 60.1 |
| Jina's code model | 67.2 | 58.4 |
| voyage-code-002 | 68.5 | 56.3 |

CodeRankEmbed is the default because it matched voyage-code-4 in the Arko evaluation
below. Jina scored much lower but ran a little faster because it used fewer tokens for
code (about 14% fewer on the Arko snapshot).

## Precision

Three linear layers after attention account for most of the weights and computation.
The output projection and the two feed-forward layers use integer arithmetic by
default (`int8`).

- A Hadamard matrix rotates both operands of each product in blocks of 256 values. The
  rotation is orthogonal, so the products don't change. It spreads a few very large
  activations across each block so they no longer determine the quantization step for
  all the other values.
- At load time, the model quantizes weights to 7 bits per output channel. At run time,
  it quantizes activations to 8 bits per token. It sums the products exactly in 32-bit
  integers and scales the sums back to f32.
- The query, key, and value projection stays in f32 along with attention, embeddings,
  layer norms, pooling, and normalization. Softmax amplifies errors in queries and
  keys. Quantizing this projection alone to int8 changes the vectors more than
  quantizing all three other layers together.

On x86 CPUs with AVX2, the kernel selects `vpmaddubsw` at run time to multiply bytes.
This instruction adds pairs of byte products into 16 bits with saturation. Using 7-bit
weights with 8-bit activations keeps each sum within the 16-bit range.

Other CPUs use plain Rust that the compiler vectorizes for the target. On ARM CPUs
with the dot product extension, including Apple Silicon, the inner loop compiles to
`sdot` instructions. The AVX2 and plain Rust kernels produce identical integer sums.

`local:f32` runs the model as trained. Int8 embeds about 1.4 times as fast and uses
0.2 GB less memory. Its vectors have a cosine similarity of at least 0.998 to the f32
vectors. Both precisions found the same answers in the
[Arko evaluation](#measurements).

## How it runs

The `tokenizers` crate uses the model's `tokenizer.json` and the pure-Rust fancy-regex
engine. The model embeds the entire text. Default chunks fit within the 8,192-token
limit. Longer texts run in windows of up to 8,192 tokens including the model's special
tokens and the query prefix. The final vector is the mean of the window vectors
weighted by the number of text tokens in each window and normalized to unit length.

Each build request contains up to 256 texts and 8,192 tokens. The encoder packs texts
back to back without padding. The linear layers process all tokens in one pass.
Attention runs separately for each text, head, and block of 128 query rows.

The int8 layers run as described above. For f32 matrix products, `gemm` selects
AVX-512, AVX2, or NEON kernels at run time. The loader widens f16 weights. Softmax and
SiLU use a polynomial approximation of the exponential that the compiler can
vectorize.

A dedicated rayon pool uses `threads()` workers (`ARKO_INDEX_THREADS`). You can
override the count with `LocalEmbedder::with_threads`. The loader quantizes weights on
the same pool. Loading CodeRankEmbed takes about 0.7 s including checksum
verification.

The model uses mean or `[CLS]` pooling according to its training and normalizes the
output to unit length. The `tokens` count in the build statistics measures work rather
than charges. `--max-embed-tokens` still limits the work per run.

CodeRankEmbed uses 0.34 GB in int8 or 0.57 GB in f32 after loading. A forward pass
adds about 58 KB per token in flight. With 8,192 tokens, memory peaks at 0.8 GB in
int8 and 1.0 GB in f32. Reduce `with_batch_tokens` to lower the peak. Loading peaks at
1.0 GB in int8 and 1.2 GB in f32 while the model file is in memory.

The feature adds gemm, pulp, rayon, tokenizers, and libm. All are pure Rust, so
`cargo tree -p arko_index --features local-embed -e normal,build --target all -i cc`
prints nothing.

## GPUs

Both GPU features run the same models with burn tensors in pure Rust.
`local-embed-gpu` uses wgpu with Vulkan, Metal, or DirectX 12. `local-embed-cuda` uses
CUDA on NVIDIA GPUs.

cubecl loads the CUDA driver and NVRTC at startup and compiles kernels at run time.
Building requires no CUDA toolkit. To run, install the driver, NVRTC, and toolkit
headers (cudart, crt, and CCCL). Use a CUDA version no newer than the driver supports.

The runtime looks for the toolkit in `CUDA_PATH`, then `/usr/local/cuda`, `/opt/cuda`,
or `/usr` (with `nvcc`). It finds `libnvrtc` on the library path. You can also unpack
NVIDIA's `cuda_nvrtc`, `cuda_cudart`, and `cuda_cccl` archives and the `include/crt`
folder from `cuda_nvcc` into one directory and set `CUDA_PATH` to it.

```sh
cargo build --release -p arko_index --features local-embed-cuda --example arko_index_cli
$CLI index2 --embed local:gpu ./repo ./index-state          # CodeRankEmbed in f32 on the GPU
$CLI index2 --embed local:f16:cuda ./repo ./index-state     # in f16 through CUDA
```

| Device | Runs |
|---|---|
| `auto` (the default) | Runs int8 on the CPU. For f32, prefers CUDA if the build supports it and an NVIDIA GPU and NVRTC are available. Otherwise uses a discrete GPU through wgpu or falls back to the CPU. For f16 and bf16, uses `gpu`. |
| `cpu` | int8 and f32 |
| `gpu` | CUDA if available, otherwise the first GPU found by wgpu (discrete GPUs first). |
| `cuda`, `wgpu` | The specified backend. |

`--embed local[:NAME][:PRECISION][:DEVICE]` selects a device for one command and its
background embedding process. Set `ARKO_INDEX_EMBED_DEVICE` to select a device for all
commands.

In Rust, pass a `Device` to `LocalEmbedder::load_on`. To defer loading, use
`Placement::find` to find the device without reading the model, then
`LocalEmbedder::load_placed` when you need it. The CLI checks the device at startup to
report missing GPUs immediately and loads the model on the first embedding request.

GPUs default to `f32`. You can request `f16` or, on CUDA only, `bf16`. Both use 16-bit
weights and inputs for every matrix product. Layer norms, softmax, residual sums, and
pooling stay in f32. Precision is part of the vector identity but the device isn't.
CPU and GPU f32 vectors differ by rounding and can share one index. Searches embed
queries on the CPU if it supports the index's precision.

The GPU splits and combines long texts the same way as the CPU. Each request contains
at most 1,024 texts and enough tokens for up to eight forward passes. The encoder
sorts texts by token count and groups similar lengths in batches of at most 4,096
tokens including padding (`with_batch_tokens`). It masks padded keys out of attention
and returns vectors in input order. Smaller batches ran faster on the
[GPUs measured](#gpu-speed).

Each tensor must fit in one device buffer. On wgpu the limit is the adapter's largest
storage buffer (128 MiB on Mesa's llvmpipe). On CUDA it's a quarter of GPU memory. A
batch holds at most one buffer of hidden states. Attention splits query rows into
blocks if scores would exceed that limit or 64M values (256 MB in f32). The query, key,
and value projection and feed-forward layer process tokens in blocks if their outputs
would exceed those limits.

The background process holds the GPU only while embedding. When the owner exits, the
process finishes its current request and exits. The driver frees its resources.

cubecl compiles each kernel on first use and times variants for each new shape. This
takes about two minutes on a new machine. It caches timings in the user's cache
directory (`~/.cache/cubecl` on Linux). On CUDA it also caches compiled kernels
(`~/.cache/cubecl/kernels/`, about 120 MB per GPU architecture and NVRTC version).
Later runs start in seconds.

A NaN or infinite value in a vector fails the request. In f16, the model scales
queries before multiplying by keys to keep scores well below the largest representable
value.

The GPU features add burn 0.21 (tensor, ndarray, wgpu, and CUDA crates), cubecl, wgpu,
and cudarc. These dependencies are Rust only, so
`cargo tree -p arko_index --features local-embed-cuda,local-embed-gpu -e normal,build --target all -i cc`
also prints nothing.

burn's operation fusion is off. On an L4 through CUDA and Vulkan and an RTX 5090
through CUDA, fused kernels returned incorrect vectors for entire batches of some
shapes. The same operations produced correct vectors without fusion.
`local_embed_device_bench` measures a device and precision on a fixed corpus and
compares the vectors with a reference run.

## Tests

```sh
cargo test -p arko_index --features local-embed
cargo test -p arko_index --features local-embed --test local_embed -- --ignored   # downloads both models
```

For both models, the ignored tests compare f32 vectors with PyTorch output to a
tolerance of 2·10⁻⁴. They also compare int8 vectors with f32 vectors.

## Measurements

### Speed

CodeRankEmbed ran on 6 cores of an Intel Core i9-13980HX laptop CPU in a virtual
machine with AVX2. Each run embedded 150 whole chunks sampled evenly from the Arko
evaluation snapshot (327 tokens per chunk on average). The table shows the better of
two runs:

| Threads | f32 chunks/s | f32 tokens/s | int8 chunks/s | int8 tokens/s | int8 / f32 |
|---|---|---|---|---|---|
| 1 | 1.31 | 428 | 1.83 | 596 | 1.39 |
| 2 | 2.38 | 777 | 3.37 | 1,100 | 1.42 |
| 4 | 4.07 | 1,329 | 5.66 | 1,849 | 1.39 |
| 6 | 5.55 | 1,815 | 7.64 | 2,496 | 1.38 |

At 6 threads, CodeRankEmbed took 982 s in int8 and 1,384 s in f32 for the full
snapshot (7,521 chunks, 2.35 million tokens). Jina processed 7.8 chunks/s in int8 and
6.0 in f32. Embedding a query takes about 20 ms. See [How it runs](#how-it-runs) for
memory use.

### GPU speed

On an NVIDIA GeForce RTX 5090 through CUDA 13.2, CodeRankEmbed processed 1,000 code
chunks (225,638 tokens, median 132 per chunk). Requests matched those of an index
build. The kernels were already compiled and tuned. Throughput varied with batch size:

| Batch tokens | f32 texts/s | f32 tokens/s | f16 texts/s | f16 tokens/s | Padding |
|---|---|---|---|---|---|
| 4,096 | 548 | 124k | 706 | 159k | 17% |
| 8,192 | 466 | 105k | 566 | 128k | 21% |
| 16,384 | 402 | 91k | 470 | 106k | 25% |

For each of 130 sample chunks, both GPU precisions reached a cosine similarity of at
least 0.999997 to the CPU f32 vector. Two chunks were near the 8,192-token limit.
Compiling and tuning the kernels took 130 to 145 s on the first run. The first pass on
a later run took 2.2 s.

With burn's operation fusion enabled and 16,384 tokens per batch, an NVIDIA L4 ran f32
at 95 texts/s through CUDA and 55 through Vulkan. Fusion made the RTX 5090 1.6 times
as fast in f16 at 8,192 tokens per batch.

### Int8 against f32

The table compares each chunk's int8 and f32 vectors by cosine similarity. The sample
covered 3,000 chunks of the snapshot for CodeRankEmbed and 600 for Jina.

| Model | Lowest | 1st percentile | Median | Mean |
|---|---|---|---|---|
| CodeRankEmbed | 0.9982 | 0.9984 | 0.9989 | 0.9989 |
| jina-embeddings-v2-base-code (600 chunks) | 0.9989 | 0.9990 | 0.9993 | 0.9993 |

`dense_live_check` compared retrieval in both precisions on the Arko evaluation
snapshot (7,521 chunks and 19 questions with known answers):

| Model | Mode | Depth | Definitions | Callers | Behaviour |
|---|---|---|---|---|---|
| none | lexical | 4/9 | 4/4 | 4/7 | 3/6 |
| CodeRankEmbed, f32 | dense | 9/9 | 4/4 | 2/7 | 5/6 |
| CodeRankEmbed, f32 | hybrid | 9/9 | 4/4 | 2/7 | 4/6 |
| CodeRankEmbed, int8 | dense | 9/9 | 4/4 | 2/7 | 5/6 |
| CodeRankEmbed, int8 | hybrid | 9/9 | 4/4 | 2/7 | 4/6 |

Both precisions found the same answers. For every question the top ten results shared
9 or 10 chunks, averaging 9.7 in dense mode and 9.8 in hybrid mode. In each mode, 18
of the 19 questions had the same first result.

### Against voyage-code-4

The same evaluation compared voyage-code-4 with both local models in f32:

| Model | Mode | Depth | Definitions | Callers | Behaviour |
|---|---|---|---|---|---|
| voyage-code-4 | dense | 9/9 | 4/4 | 2/7 | 4/6 |
| voyage-code-4 | hybrid | 8/9 | 4/4 | 2/7 | 4/6 |
| CodeRankEmbed | dense | 9/9 | 4/4 | 2/7 | 5/6 |
| CodeRankEmbed | hybrid | 9/9 | 4/4 | 2/7 | 4/6 |
| jina-embeddings-v2-base-code | dense | 5/9 | 4/4 | 2/7 | 2/6 |
| jina-embeddings-v2-base-code | hybrid | 7/9 | 4/4 | 2/7 | 3/6 |

The models differed more in their top ten results than in the answers they found. The
table compares each local model with voyage-code-4 over 19 questions:

| Model | Mode | Mean chunks shared in top ten | Questions with same first result |
|---|---|---|---|
| CodeRankEmbed | dense | 4.3 (2 to 7) | 9 |
| CodeRankEmbed | hybrid | 6.5 (4 to 8) | 12 |
| Jina | dense | 3.7 | 3 |
| Jina | hybrid | 6.1 | 4 |

### On a server

In f32, CodeRankEmbed took 330 s to embed 7,438 chunks from the Arko repository (22
chunks/s). It ran on 40 threads of an AMD EPYC 9354P (Zen 4, AVX-512) shared with
other jobs. The 50.3 MB of index state included 23.0 MB of vectors, 23.1 MB of
embedding cache and 4.2 MB of lexical index. AVX-512 made f32 matrix products 54%
faster than AVX2 on this CPU.
