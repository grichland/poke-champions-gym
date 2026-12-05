Run s20261205-shipped-pcsa:league-trained-00400.pt, 2 workers x 1 torch threads. 2026-12-05 14:37

| A | B | budget | games (pairs) | A score % | 95% CI (pairs) | Wilson | A ms/dec | B ms/dec | A max ms | A late | A fallback | A depth | A cut % | turns | s/game |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| pcsa | tower | 1500 | 2 (1) | 100.0 | --- | 34.2-100.0 | 722 | 0 | 1452 | 0 | 0 | 2.23 | 76.9 | 6.5 | 7.6 |
| pcsa | tower | 4000 | 2 (1) | 100.0 | --- | 34.2-100.0 | 1976 | 0 | 4516 | 0 | 0 | 2.69 | 30.8 | 6.5 | 14.2 |

Option strings played:
- pcsa: `lookahead@depth=3,worlds=24,blend=0.5,rules=1,onemega=1,unseen=1,previewdraws=3,budget_ms=1500,previewplayouts=0,previewms=1500` vs tower: `tower`
- pcsa: `lookahead@depth=3,worlds=24,blend=0.5,rules=1,onemega=1,unseen=1,previewdraws=3,budget_ms=4000,previewplayouts=0,previewms=1500` vs tower: `tower`

late: decisions past budget x 12/9 (a live timeout at that scale). depth: mean depth reached over searched decisions; cut %: searched decisions the budget pruned or dropped a level of. Budgets here are far below the live 9000 ms: the depth reached and so the ranking of settings may not transfer; check the leaders at a second, larger budget (--budgets 300,800).
