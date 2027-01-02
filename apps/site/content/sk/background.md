<!-- source-sha256: 5a0c0dcff11fd9bc -->
Úloha pokračuje aj po zatvorení terminálu. Otázka na vás počká, nech to trvá akokoľvek dlho.

{{code}}

`stayput attach` bez názvu ukáže reláciu, ktorá čaká na vaše rozhodnutie, alebo najnovšiu. S voľbou
`stayput start --worktree` sa práca robí na vlastnej vetve Gitu, v priečinku vedľa projektu.

`stayput search "text"` prehľadá všetky rozhovory, `stayput export notes` jeden vypíše ako Markdown a
`stayput branch notes --back 1` pokračuje v kópii od skoršieho miesta. S voľbou `--wait` dostane skript odpoveď
a návratový kód: [docs/scripts.md](docs/scripts.md) (po anglicky).

`stayput terminal` otvorí shell, ktorý beží ďalej, aj keď zavriete jeho okno. **Ctrl-B a potom D** ho opustí,
`stayput attach` ho vráti. Je to váš vlastný shell, bez izolácie.
