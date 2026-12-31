<!-- source-sha256: 4e2dd0480e500ae0 -->
Úloha pokračuje aj po zatvorení terminálu. Otázka na vás počká, nech to trvá akokoľvek dlho.

{{code}}

`vatra attach` bez názvu ukáže reláciu, ktorá čaká na vaše rozhodnutie, alebo najnovšiu. S voľbou
`vatra start --worktree` sa práca robí na vlastnej vetve Gitu, v priečinku vedľa projektu.

`vatra terminal` otvorí shell, ktorý beží ďalej, aj keď zavriete jeho okno. **Ctrl-B a potom D** ho opustí,
`vatra attach` ho vráti. Je to váš vlastný shell, bez izolácie.
