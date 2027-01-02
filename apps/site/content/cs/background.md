<!-- source-sha256: 5a0c0dcff11fd9bc -->
Úloha pokračuje i po zavření terminálu. Otázka na vás počká, ať to trvá jakkoli dlouho.

{{code}}

`stayput attach` bez názvu ukáže relaci, která čeká na vaše rozhodnutí, nebo nejnovější. S volbou
`stayput start --worktree` se práce dělá na vlastní větvi Gitu, ve složce vedle projektu.

`stayput search "text"` prohledá všechny rozhovory, `stayput export notes` jeden vypíše jako Markdown a
`stayput branch notes --back 1` pokračuje v kopii od dřívějšího místa. S volbou `--wait` dostane skript odpověď
a návratový kód: [docs/scripts.md](docs/scripts.md) (anglicky).

`stayput terminal` otevře shell, který běží dál, i když zavřete jeho okno. **Ctrl-B a potom D** ho opustí,
`stayput attach` ho vrátí. Je to váš vlastní shell, bez izolace.
