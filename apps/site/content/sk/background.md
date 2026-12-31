<!-- source-sha256: e4a0e395ca9232e5 -->
Úloha pokračuje aj po zatvorení terminálu. Otázka na vás počká, nech to trvá akokoľvek dlho.

{{code}}

`pahreba attach` bez názvu ukáže reláciu, ktorá čaká na vaše rozhodnutie, alebo najnovšiu. S voľbou
`pahreba start --worktree` sa práca robí na vlastnej vetve Gitu, v priečinku vedľa projektu.

`pahreba search "text"` prehľadá všetky rozhovory, `pahreba export notes` jeden vypíše ako Markdown a
`pahreba branch notes --back 1` pokračuje v kópii od skoršieho miesta. S voľbou `--wait` dostane skript odpoveď
a návratový kód: [docs/scripts.md](docs/scripts.md) (po anglicky).

`pahreba terminal` otvorí shell, ktorý beží ďalej, aj keď zavriete jeho okno. **Ctrl-B a potom D** ho opustí,
`pahreba attach` ho vráti. Je to váš vlastný shell, bez izolácie.
