<!-- source-sha256: 0b28c0af135e296d -->
Potřebujete Rust 1.95 nebo novější, [llama.cpp](https://github.com/ggml-org/llama.cpp) (na macOS
`brew install llama.cpp`) a na Linuxu balíček `bubblewrap`. Model musí umět volat nástroje. Zkoušeli jsme
Qwen3.5 4B. Poslední řádek ho při prvním spuštění stáhne, má 2,7 GB, a běží dál.

{{code}}

Potom ve druhém terminálu, ve složce, ve které chcete pracovat:

{{code}}

`stayput undo` vrátí poslední změnu i s tím, co jste ve stejných souborech během příkazu změnili vy.
Ostatní příkazy vypíše `stayput --help`. Pokud shell nenajde `stayput`, přidejte do `PATH` složku `~/.cargo/bin`.
