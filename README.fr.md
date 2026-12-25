# Tamis

[Ouvrir la page](https://imtoocompedidiv.github.io/tamis/) · [English](README.md)

Déposez un fichier CSV de plusieurs gigaoctets sur la page. Les premières lignes s'affichent aussitôt, et tout le fichier est lu en quelques secondes. On peut alors le parcourir en entier, voir ce que contient chaque colonne, filtrer, trier, nettoyer, puis exporter le résultat. Le fichier est lu par l'onglet, sur votre ordinateur, et n'est envoyé nulle part.

[![Un registre de 8 millions de commandes. Au-dessus de chaque colonne, ses valeurs s'entassent en grains sur la toile d'un tamis. Une recherche garde 303 514 lignes, dont les grains sont en laiton.](docs/table-fr.png)](https://imtoocompedidiv.github.io/tamis/)

Pour essayer sans fichier, un générateur écrit un registre fictif, de 10 Go au plus, à mesure que Tamis le lit. Trois fichiers publics peuvent aussi être ouverts : les prénoms donnés en France depuis 1900, les aéroports du monde et les codes postaux français.

## Ce qu'il fait

**Lire.** Tamis trouve comment le fichier est écrit : virgule, point-virgule, tabulation ou barre verticale, UTF-8 ou Windows-1252, noms de colonnes sur la première ligne ou non. S'il se trompe, on le corrige et le fichier est relu.

**Les colonnes.** L'en-tête de chaque colonne donne son type, son étendue ou le nombre de ses valeurs différentes, et la forme de leur répartition. Les cases vides sont celles qui passent à travers la toile. Un clic ouvre le détail, avec les valeurs les plus fréquentes et ce qui surprend, comme des dates ambiguës ou des virgules décimales parmi des points.

**Filtrer.** La recherche ignore les majuscules et les accents. Un intervalle se choisit en tirant sur le dessin d'une colonne. Toute la page suit : les en-têtes dessinent les lignes gardées devant les autres, et la barre qui représente le fichier montre où elles se trouvent.

**Trier.** N'importe quelle colonne, sur tout le fichier, selon les nombres, les dates ou les textes.

**Nettoyer.** Neuf règles, des espaces en trop aux montants écrits à la française ou à l'anglaise. Tamis propose celles que les colonnes appellent. Chacune est d'abord essayée sur tout le fichier. Elle dit combien de cases elle changerait, exemples à l'appui, et combien elle en laisse telles quelles parce qu'elles peuvent se lire de deux façons. Les doublons sont cherchés sur les colonnes de votre choix, une fois les règles appliquées.

![Une règle à l'essai, avec le nombre de montants qui changeraient et des exemples avant et après](docs/clean-fr.png)

**Exporter.** Le nouveau fichier est écrit directement sur le disque quand le navigateur le permet. Il est accompagné d'un journal de chaque case changée et d'un compte rendu de ce qui a été fait.

## Comment ça marche

Le moteur est écrit en Rust, sans aucune dépendance, et compilé en WebAssembly avec SIMD. La page est en JavaScript, sans cadriciel ni empaqueteur.

**Des fils sans mémoire partagée.** Pour partager leur mémoire, les fils d'exécution ont besoin d'en-têtes HTTP que GitHub Pages n'envoie pas. Chacun a donc son propre module WebAssembly et lit ses propres tranches du fichier, de 1 à 4 Mio.

**Les guillemets, depuis le milieu d'un fichier.** Une virgule ou une fin de ligne entre guillemets ne sépare rien, et un fil qui commence au milieu d'un fichier ne peut pas savoir s'il est entre guillemets. On peut deviner, puis relire en cas d'erreur [1]. Tamis suit tous les états possibles à la fois, 64 octets par 64 octets, comme Mytkowicz, Musuvathi et Schulte le font pour n'importe quel automate [2]. Ici, il y en a trois. Pour chaque tranche, on obtient ainsi l'état à la fin selon l'état au début, et ces tables se composent de la première tranche à la dernière. Les états se rejoignent en général au bout de quelques centaines d'octets. Sinon, le fil attend la réponse de la tranche précédente. Aucune tranche n'est lue deux fois. Les masques de guillemets viennent de simdjson [3].

**Une seule lecture pour tout.** L'index et le portrait des colonnes viennent de la même lecture. Les valeurs différentes sont comptées par HyperLogLog [4] avec l'estimateur d'Ertl [5], dont l'erreur type est de 0,8 %, et les plus fréquentes par l'algorithme de Misra et Gries [6]. Les bornes des dessins sont choisies d'avance d'après 32 extraits, puis chaque valeur est comptée à sa place. Quand les valeurs se pressent près du minimum, ces bornes suivent les nombres normaux de la norme ISO 3, comme les ouvertures des tamis de laboratoire.

**Les lignes à la demande.** La page ne contient jamais le fichier. Elle garde la place d'une ligne tous les 32 Kio et relit celles qui sont à l'écran. Quatre-vingts millions de lignes dépassent la hauteur qu'un navigateur accepte pour un élément, alors le tableau se déplace sur un élément plus court, une idée de [SlickGrid](https://github.com/6pac/SlickGrid).

**Un tri en plusieurs passages.** Chaque passage sur le fichier recueille les plus petites clés qui ne sont pas encore placées, autant qu'il en tient dans 96 Mio, et les fils les fusionnent. Il en reste quatre octets par ligne. Les textes sont comparés par leurs premiers octets, et plus loin seulement entre les lignes encore à égalité.

**Un budget de mémoire.** En plus de ces 96 Mio, un tableau coûte 4 octets par ligne quand il est trié, et un bit par ligne pour un filtre comme pour les doublons. Les modules des six fils et celui du tableau occupaient 166 Mo ensemble sur un fichier de 1 Go, après un tri et une recherche de doublons. Le reste revient au navigateur. Les mesures ci-dessous donnent le total.

## Ce qui est vérifié

| Contrôle | Par rapport à |
| --- | --- |
| Tous les textes d'au plus 7 octets faits d'une lettre, d'un guillemet, d'une virgule et des deux fins de ligne, coupés à chaque paire d'endroits | la bibliothèque Rust `csv` |
| 60 000 fichiers aléatoires coupés au hasard, 2 000 autres coupés à chaque octet, et [23 fichiers](tests/corpus/corpus.json) qui ont chacun un défaut rencontré dans de vrais fichiers | la bibliothèque Rust `csv` |
| Les 23 mêmes fichiers, en tranches de toutes les tailles à partir d'un octet, puis 1 500 fichiers aléatoires à chaque exécution : cases, portraits, filtres, tris, règles, doublons, fichiers exportés | le module `csv` de Python, et une seconde écriture de tout le reste en Python ([`tests/reference`](tests/reference)) |
| La page à 1440 et 390 pixels : chaque panneau, le clavier, les deux façons d'exporter, douze millions de lignes d'un bout à l'autre | Chromium, Firefox, WebKit et le Chrome du moment |
| L'accessibilité du tableau et de chaque panneau, WCAG 2.2 AA | axe, sans aucun défaut |

Les fichiers aléatoires changent à chaque exécution, et un échec affiche la graine qui le reproduit. C'est ainsi que la comparaison a montré qu'une recherche de `xy` manquait la case écrite `"x"y`. Les mesures ci-dessous ont révélé une autre erreur. Chrome 158 abandonne le flux d'un fichier quand seule la fonction qui le lit le retient, et un tri de 1 Go ne finissait jamais. Un test trie désormais un grand fichier dans ce navigateur.

## Mesures

Les mêmes questions sont posées à Tamis, à [DuckDB-WASM](https://github.com/duckdb/duckdb-wasm) et à [PapaParse](https://www.papaparse.com/), sur le registre du générateur. Leurs réponses doivent être identiques, sinon le script s'arrête. Chaque durée est la médiane de trois essais, sauf à 10 Go, mesurés une seule fois. La mémoire est le maximum atteint par le processus de l'onglet. Le tableau du i5 vient d'un ordinateur portable avec Chromium 145, les trois autres des machines de [GitHub Actions](https://github.com/Imtoocompedidiv/tamis/actions/runs/51813090270) avec Chrome 158.

<!-- bench -->

| 1 Go, 8 213 318 lignes. Intel(R) Xeon(R) 6975P-C, 4 fils | Tamis | DuckDB-WASM | PapaParse |
| --- | ---: | ---: | ---: |
| Tout lire et décrire chaque colonne | 3,0 s, 111 Mo | 9,2 s, 1 154 Mo | 10,2 s, 661 Mo |
| Compter les lignes |  | 3,1 s, 1 513 Mo |  |
| Compter les commandes d'une ville | 2,0 s, 192 Mo | 3,0 s, 1 513 Mo | 10,3 s, 563 Mo |
| Trier par adresse électronique et montrer le milieu | 6,1 s, 348 Mo | 8,5 s, 2 308 Mo |  |
| Deux règles, doublons retirés, nouveau fichier écrit | 18,4 s, 345 Mo |  |  |

| 1 Go, 8 213 318 lignes. 12th Gen Intel(R) Core(TM) i5-1235U, 12 fils | Tamis | DuckDB-WASM | PapaParse |
| --- | ---: | ---: | ---: |
| Tout lire et décrire chaque colonne | 2,6 s, 266 Mo | 14,4 s, 1 443 Mo | 14,0 s, 503 Mo |
| Compter les lignes |  | 5,0 s, 2 274 Mo |  |
| Compter les commandes d'une ville | 1,8 s, 344 Mo | 4,7 s, 2 235 Mo | 14,2 s, 517 Mo |
| Trier par adresse électronique et montrer le milieu | 6,4 s, 589 Mo | 11,8 s, 3 290 Mo |  |
| Deux règles, doublons retirés, nouveau fichier écrit | 18,0 s, 671 Mo |  |  |

| 2,5 Go, 20 471 898 lignes. AMD EPYC 9V74 80-Core Processor, 4 fils | Tamis | DuckDB-WASM | PapaParse |
| --- | ---: | ---: | ---: |
| Tout lire et décrire chaque colonne | 8,0 s, 164 Mo | 23,9 s, 1 855 Mo | 26,2 s, 588 Mo |
| Compter les lignes |  | 8,3 s, 3 007 Mo |  |
| Compter les commandes d'une ville | 6,2 s, 230 Mo | 8,5 s, 3 707 Mo | 26,4 s, 445 Mo |
| Trier par adresse électronique et montrer le milieu | 37,3 s, 459 Mo | 21,6 s, 4 819 Mo |  |
| Deux règles, doublons retirés, nouveau fichier écrit | 71,8 s, 453 Mo |  |  |

| 10 Go, 81 533 577 lignes. INTEL(R) XEON(R) PLATINUM 8573C, 4 fils | Tamis |
| --- | ---: |
| Tout lire et décrire chaque colonne | 36,2 s, 228 Mo |
| Compter les commandes d'une ville | 25,5 s, 231 Mo |
| Trier par adresse électronique et montrer le milieu | 547,5 s, 838 Mo |

<!-- /bench -->

Tamis dispose de six fils sur l'ordinateur portable et de deux chez GitHub. Les deux autres outils en ont un seul. DuckDB-WASM existe aussi avec des fils, pour les sites qui envoient les en-têtes nécessaires, mais sur le fichier de 1 Go il s'est arrêté sur une erreur sur le portable et n'a pas répondu en vingt minutes chez GitHub. À la première question, PapaParse compte seulement les lignes. Tamis les a déjà comptées quand il a lu le fichier.

À 2,5 Go, DuckDB trie plus vite que Tamis avec deux fils, et y consacre dix fois plus de mémoire. Tamis relit le fichier à chaque passage, si bien que ses tris ralentissent plus vite que le fichier ne grandit, jusqu'à neuf minutes pour 10 Go.

DuckDB est interrogé sur le fichier lui-même, comme Tamis. Avec le fichier d'abord importé dans une table, ses réponses suivantes seraient plus rapides, ce qui n'est pas mesuré ici. C'est aussi un moteur SQL complet, alors que Tamis répond à quelques questions connues d'avance.

Hors d'un navigateur, avec un seul fil et le fichier en mémoire, le même fichier sur une autre machine de GitHub donne ces débits, chacun le meilleur de cinq essais.

| Rust, un fil, 1 Go | Go/s |
| --- | ---: |
| Tamis suit les guillemets | 5,09 |
| Tamis trouve les lignes | 2,23 |
| Tamis lit chaque case | 1,33 |
| La bibliothèque `csv` lit chaque case | 0,73 |
| Tamis décrit les colonnes | 0,34 |

## Limites

- Les fichiers en UTF-16 sont refusés, avec la façon de les convertir.
- Une ligne de plus de 16 Mio est coupée à l'écran. L'export la recopie telle quelle, sans appliquer les règles.
- Un tableau a deux milliards de lignes au plus.
- Le séparateur est deviné simplement, d'après les 256 premiers Kio. Van den Burg, Nazábal et Sutton [7] décrivent une meilleure méthode pour les fichiers très irréguliers.
- Le fichier doit rester à sa place, puisque les cases y sont relues. S'il change ou s'il est déplacé, la page le dit et s'arrête.
- Dans WebKit, sur un très grand tableau, un mouvement de la molette s'arrête parfois trop tôt, environ une fois toutes les 1 400 lignes.

## Le lancer

Il faut Rust 1.97 avec la cible `wasm32-unknown-unknown`, Node 22 et, pour la comparaison, Python 3.14.

```sh
npm run build && npm run serve            # http://localhost:4900/tamis/
cargo test --release                      # le moteur
python tests/compare.py --rounds 300      # les mêmes réponses que Python
npm ci && npx playwright-core install chromium
npm test                                  # la page, dans Chromium

cargo run --release -p tamis-cli -- generate 1000000000 bench/files/ledger.csv
cargo run --release -p tamis-cli -- bench bench/files/ledger.csv
npm ci --prefix bench && node bench/run.mjs bench/files/ledger.csv
```

| Où | Quoi |
| --- | --- |
| `crates/engine` | guillemets, lignes, portraits, filtres, clés, règles, générateur |
| `crates/wasm`, `crates/cli` | le module de la page, la ligne de commande |
| `web/engine` | fils, tranches, tri en plusieurs passages, export |
| `web/page` | le tableau, les en-têtes des colonnes, les panneaux |
| `tests` | le corpus, la référence en Python, la page dans un navigateur |
| `bench` | les autres outils, les durées et la mémoire |

## Sources

1. C. Ge, Y. Li, E. Eilebrecht, B. Chandramouli, D. Kossmann, « Speculative distributed CSV data parsing for big data analytics », *SIGMOD*, 2019. [doi](https://doi.org/10.1145/3299869.3319898)
2. T. Mytkowicz, M. Musuvathi, W. Schulte, « Data-parallel finite-state machines », *ASPLOS*, 2014. [doi](https://doi.org/10.1145/2541940.2541988)
3. G. Langdale, D. Lemire, « Parsing gigabytes of JSON per second », *The VLDB Journal* 28, 2019. [doi](https://doi.org/10.1007/s00778-019-00578-5)
4. P. Flajolet, É. Fusy, O. Gandouet, F. Meunier, « HyperLogLog: the analysis of a near-optimal cardinality estimation algorithm », *DMTCS Proceedings*, 2007. [doi](https://doi.org/10.46298/dmtcs.3545)
5. O. Ertl, « New cardinality estimation algorithms for HyperLogLog sketches », 2017. [arXiv](https://arxiv.org/abs/1702.01284)
6. J. Misra, D. Gries, « Finding repeated elements », *Science of Computer Programming* 2, 1982. [doi](https://doi.org/10.1016/0167-6423(82)90012-0)
7. G. J. J. van den Burg, A. Nazábal, C. Sutton, « Wrangling messy CSV files by detecting row and type patterns », *Data Mining and Knowledge Discovery* 33, 2019. [doi](https://doi.org/10.1007/s10618-019-00646-y)

La grammaire part de la [RFC 4180](https://www.rfc-editor.org/rfc/rfc4180) et donne aux fichiers mal formés le sens que leur donne le module `csv` de Python.

Les fichiers publics sont les [prénoms](https://www.insee.fr/fr/statistiques/8595130?sommaire=8595113) de l'Insee et les [codes postaux](https://www.data.gouv.fr/datasets/base-officielle-des-codes-postaux) de La Poste, sous Licence Ouverte 2.0, et les aéroports d'[OurAirports](https://ourairports.com/data/), dans le domaine public. La police est [National Park](https://github.com/benhoepner/National-Park), de The National Park Project Authors, sous SIL Open Font License.

## Crédits

Conçu et écrit par Claude (Anthropic) sur le compte Imtoocompedidiv, avec carte blanche de son propriétaire. La version précédente de ce dépôt, un petit outil de nettoyage en React, était celle du propriétaire. Les règles et leur trace en viennent. Licence MIT.
