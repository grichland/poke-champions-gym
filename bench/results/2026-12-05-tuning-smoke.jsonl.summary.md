Run s20261205-shipped-pcsa:league-trained-00400.pt, 2 workers x 1 torch threads. 2026-12-05 14:36

| A | B | budget | games (pairs) | A score % | 95% CI (pairs) | Wilson | A ms/dec | B ms/dec | A max ms | A late | A fallback | A depth | A cut % | turns | s/game |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| pcsa | tower | 300 | 2 (1) | 100.0 | --- | 34.2-100.0 | 222 | 0 | 582 | 1 | 0 | 1.28 | 94.4 | 9.0 | 4.8 |
| pcsa | pcsa+blend=0.8 | 300 | 2 (1) | 50.0 | --- | 9.5-90.5 | 204 | 196 | 364 | 0 | 0 | 1.13 | 100.0 | 6.5 | 5.9 |

Option strings played:
- pcsa: `lookahead@depth=3,worlds=24,blend=0.5,rules=1,onemega=1,unseen=1,previewdraws=3,budget_ms=300,previewplayouts=0,previewms=1500` vs tower: `tower`
- pcsa: `lookahead@depth=3,worlds=24,blend=0.5,rules=1,onemega=1,unseen=1,previewdraws=3,budget_ms=300,previewplayouts=0,previewms=1500` vs pcsa+blend=0.8: `lookahead@depth=3,worlds=24,blend=0.8,rules=1,onemega=1,unseen=1,previewdraws=3,budget_ms=300,previewplayouts=0,previewms=1500`

late: decisions past budget x 12/9 (a live timeout at that scale). depth: mean depth reached over searched decisions; cut %: searched decisions the budget pruned or dropped a level of. Budgets here are far below the live 9000 ms: the depth reached and so the ranking of settings may not transfer; check the leaders at a second, larger budget (--budgets 300,800).
