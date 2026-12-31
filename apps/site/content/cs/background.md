<!-- source-sha256: ce09f4f53af1f3ad -->
Úloha pokračuje i po zavření terminálu. Otázka na vás počká, ať to trvá jakkoli dlouho.

{{code}}

`vatra attach` bez názvu ukáže relaci, která čeká na vaše rozhodnutí, nebo nejnovější. S volbou
`vatra start --worktree` se práce dělá na vlastní větvi Gitu, ve složce vedle projektu.

`vatra search "text"` prohledá všechny rozhovory, `vatra export notes` jeden vypíše jako Markdown a
`vatra branch notes --back 1` pokračuje v kopii od dřívějšího místa. S volbou `--wait` dostane skript odpověď
a návratový kód: [docs/scripts.md](docs/scripts.md) (anglicky).

`vatra terminal` otevře shell, který běží dál, i když zavřete jeho okno. **Ctrl-B a potom D** ho opustí,
`vatra attach` ho vrátí. Je to váš vlastní shell, bez izolace.
