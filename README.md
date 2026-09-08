# Facit

Facit is a fast, native calculation notebook inspired by Numi. Write calculations as text and see every result update immediately in an aligned column.

It is built with Rust and [egui](https://github.com/emilk/egui). There is no Electron, embedded browser, account, cloud service, or telemetry.

![Facit showing live calculations, variables, unit conversions, and aligned results](assets/facit.png)

## Highlights

- Live, line-by-line calculations with normal arithmetic precedence
- Exponentiation with `^` and square roots with `sqrt(...)`
- Variables and automatic downstream reevaluation
- `ans` and `prev` references to the preceding successful result
- Exact arbitrary-precision rational arithmetic—no floating-point surprises
- Both periods and commas are accepted as decimal points
- Compact number suffixes: `k` for thousand, `M` for million, `B` for billion, and `T` for trillion
- Currency, time, distance, weight, and speed quantities
- Explicit conversions such as `5 km as m`
- Derived calculations such as distance divided by time
- Syntax highlighting and inline errors
- Click any result to copy it without visual thousands separators
- Configurable display precision from 0–8 decimal places
- Portable autosave to `facit.txt` beside the executable
- Native borderless interface

## Example

```text
# Income calculation
hours = 37.5
rate = $48
gross = hours * rate
tax = gross * 0.24
net = gross - tax

# Unit conversion and derived speed
distance = 500 km
travel_time = 2 h
speed = distance / travel_time
speed as m/s

# Exact even with very large numbers
452345234523452345235634564353
0.1 + 0.2
1 / 3 * 3
2^31
sqrt(2)
```

## Supported units

| Family | Units and aliases |
| --- | --- |
| Currency | `$`, `USD`, `€`, `EUR`, `SEK`, `kr`, `GBP` |
| Time | months, weeks, days, hours, minutes, seconds and common abbreviations |
| Distance | km, m, cm, mm and long-form names |
| Weight | kg, g, mg, lb/lbs and long-form names |
| Speed | `km/h`, `km/hr`, `m/s`, `mph` |

Currency exchange rates are deliberately not included. Mixed unit operations without a defined conversion fall back to arithmetic on the displayed magnitudes.

## Download and portability

Download `facit.exe` from the [latest GitHub release](https://github.com/mangefox/facit/releases/latest) and place it in any writable folder. The Microsoft C runtime is statically linked; only standard Windows system libraries are required.

Facit creates `facit.txt` beside the executable and saves the document there automatically. Move or share the EXE and text file together to carry the document with you. The EXE alone starts with the built-in example document.

## Keyboard shortcuts

| Shortcut | Action |
| --- | --- |
| `Ctrl+O` | Import a text document |
| `Ctrl+S` | Export a text document |

## Build from source

Install the current stable Rust toolchain, then run:

```powershell
cargo run --release
```

Windows MSVC builds statically link the C runtime through [`.cargo/config.toml`](.cargo/config.toml).

## Quality checks

```powershell
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
```

The current suite contains 137 tests covering the expression grammar, variables, exact arithmetic, powers, square roots, formatting, error handling, units, conversions, and derived operations.

## License

[MIT](LICENSE)
