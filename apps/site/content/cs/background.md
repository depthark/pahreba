<!-- source-sha256: e4a0e395ca9232e5 -->
Úloha pokračuje i po zavření terminálu. Otázka na vás počká, ať to trvá jakkoli dlouho.

{{code}}

`pahreba attach` bez názvu ukáže relaci, která čeká na vaše rozhodnutí, nebo nejnovější. S volbou
`pahreba start --worktree` se práce dělá na vlastní větvi Gitu, ve složce vedle projektu.

`pahreba search "text"` prohledá všechny rozhovory, `pahreba export notes` jeden vypíše jako Markdown a
`pahreba branch notes --back 1` pokračuje v kopii od dřívějšího místa. S volbou `--wait` dostane skript odpověď
a návratový kód: [docs/scripts.md](docs/scripts.md) (anglicky).

`pahreba terminal` otevře shell, který běží dál, i když zavřete jeho okno. **Ctrl-B a potom D** ho opustí,
`pahreba attach` ho vrátí. Je to váš vlastní shell, bez izolace.
