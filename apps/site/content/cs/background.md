<!-- source-sha256: 4e2dd0480e500ae0 -->
Úloha pokračuje i po zavření terminálu. Otázka na vás počká, ať to trvá jakkoli dlouho.

{{code}}

`vatra attach` bez názvu ukáže relaci, která čeká na vaše rozhodnutí, nebo nejnovější. S volbou
`vatra start --worktree` se práce dělá na vlastní větvi Gitu, ve složce vedle projektu.

`vatra terminal` otevře shell, který běží dál, i když zavřete jeho okno. **Ctrl-B a potom D** ho opustí,
`vatra attach` ho vrátí. Je to váš vlastní shell, bez izolace.
