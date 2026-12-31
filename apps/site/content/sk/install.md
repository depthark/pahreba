<!-- source-sha256: f7e9e3e3dc0acf97 -->
Potrebujete Rust 1.95 alebo novší, [llama.cpp](https://github.com/ggml-org/llama.cpp) (na macOS
`brew install llama.cpp`) a na Linuxe balík `bubblewrap`. Model musí vedieť volať nástroje. Skúšali sme
Qwen3.5 4B. Posledný riadok ho pri prvom spustení stiahne, má 2,7 GB, a beží ďalej.

{{code}}

Potom v druhom termináli, v priečinku, v ktorom chcete pracovať:

{{code}}

`pahreba undo` vráti poslednú zmenu aj s tým, čo ste v tých istých súboroch počas behu príkazu zmenili vy.
Ostatné príkazy vypíše `pahreba --help`. Ak shell nenájde `pahreba`, pridajte do `PATH` priečinok `~/.cargo/bin`.
