<!-- source-sha256: 0b28c0af135e296d -->
Potrebujete Rust 1.95 alebo novší, [llama.cpp](https://github.com/ggml-org/llama.cpp) (na macOS
`brew install llama.cpp`) a na Linuxe balík `bubblewrap`. Model musí vedieť volať nástroje. Skúšali sme
Qwen3.5 4B. Posledný riadok ho pri prvom spustení stiahne, má 2,7 GB, a beží ďalej.

{{code}}

Potom v druhom termináli, v priečinku, v ktorom chcete pracovať:

{{code}}

`stayput undo` vráti poslednú zmenu aj s tým, čo ste v tých istých súboroch počas behu príkazu zmenili vy.
Ostatné príkazy vypíše `stayput --help`. Ak shell nenájde `stayput`, pridajte do `PATH` priečinok `~/.cargo/bin`.
