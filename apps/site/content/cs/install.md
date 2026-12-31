<!-- source-sha256: f7e9e3e3dc0acf97 -->
Potřebujete Rust 1.95 nebo novější, [llama.cpp](https://github.com/ggml-org/llama.cpp) (na macOS
`brew install llama.cpp`) a na Linuxu balíček `bubblewrap`. Model musí umět volat nástroje. Zkoušeli jsme
Qwen3.5 4B. Poslední řádek ho při prvním spuštění stáhne, má 2,7 GB, a běží dál.

{{code}}

Potom ve druhém terminálu, ve složce, ve které chcete pracovat:

{{code}}

`pahreba undo` vrátí poslední změnu i s tím, co jste ve stejných souborech během příkazu změnili vy.
Ostatní příkazy vypíše `pahreba --help`. Pokud shell nenajde `pahreba`, přidejte do `PATH` složku `~/.cargo/bin`.
