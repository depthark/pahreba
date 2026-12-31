<!-- source-sha256: ce09f4f53af1f3ad -->
Úloha pokračuje aj po zatvorení terminálu. Otázka na vás počká, nech to trvá akokoľvek dlho.

{{code}}

`vatra attach` bez názvu ukáže reláciu, ktorá čaká na vaše rozhodnutie, alebo najnovšiu. S voľbou
`vatra start --worktree` sa práca robí na vlastnej vetve Gitu, v priečinku vedľa projektu.

`vatra search "text"` prehľadá všetky rozhovory, `vatra export notes` jeden vypíše ako Markdown a
`vatra branch notes --back 1` pokračuje v kópii od skoršieho miesta. S voľbou `--wait` dostane skript odpoveď
a návratový kód: [docs/scripts.md](docs/scripts.md) (po anglicky).

`vatra terminal` otvorí shell, ktorý beží ďalej, aj keď zavriete jeho okno. **Ctrl-B a potom D** ho opustí,
`vatra attach` ho vráti. Je to váš vlastný shell, bez izolácie.
