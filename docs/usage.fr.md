# Guide d'utilisation

[English](usage.md) | **Français**

Ce guide décrit CheckMate tel qu'il est dans la dernière version. Les changements de chaque version sont dans
[CHANGELOG.md](../CHANGELOG.md) (en anglais).

![Fenêtre principale : navigateur à gauche, viewer en split A / B au centre, outils à droite, notes de review](images/compare-split.png)

De gauche à droite : le **navigateur** du projet, le **viewer** (A / B, mode de comparaison, barre de temps
et lecture en bas), la barre d'**outils** (annotations, correction couleur, pipette, zébras, infos, export) et
les **notes de review** de la version affichée. Les captures de ce guide sont faites sur un projet de
démonstration, avec l'interface en anglais.

**Panneaux latéraux** : le navigateur et les notes de review sont séparés du viewer par une barre à poignée. La
faire glisser redimensionne le panneau ; un **double-clic** le replie (la barre reste au bord de la fenêtre) et un
nouveau double-clic le déplie à la même largeur. Tirée au-delà de la largeur minimale du panneau, la barre le
referme d'un coup (aimantation). Le menu **Affichage** coche les panneaux ouverts ; cocher un panneau le rouvre à sa
dernière largeur.

**A et B face à face** : les réglages de A sont à gauche de l'en-tête, ceux de B à droite, les modes de comparaison au
centre. Cliquer de nouveau sur le mode actif (split, différence, superposition : petit triangle), ou faire un clic droit sur l'un d'eux, ouvre ses réglages. Le
dernier bouton de la barre est le **calage de B**, le même dans tous les modes : **Aligner les débuts** (décoché : A et B
sont alignés par numéro de frame ; coché : la première frame de B est calée sur celle de A, ce que CheckMate fait tout
seul avec une vidéo ou une image fixe) et un décalage en frames, affiché alors en bleu sur le bouton. Un clic en dehors,
ou Échap, ferme ces fenêtres.

**Plein écran et canaux** (RVB, R, V, B, A, damier) : à droite de l'image, le plein écran au-dessus des outils
d'annotation et les canaux au-dessus de la correction couleur. Quand les outils sont masqués, ils sont dans le menu
**Affichage**.

**?** à côté d'un réglage : le survoler, ou cliquer dessus, pour lire ce que fait le réglage.

**Langue** : à la première installation, l'interface suit la langue du système (français si Windows est en
français, anglais sinon). Elle se change dans **Réglages > Général > Langue** ; les installations antérieures à
ce choix restent en français.

## Fonctions

<img src="images/browser.png" width="320" align="right" alt="Navigateur : shots, départements, versions et pastilles d'état">

- Navigateur : menu du **projet** et menu de son **sous-dossier** (shots, assets…), filtre de shots (« 20 » → 0020, 0120), filtre par département (entonnoir : clic = activer / éteindre, clic droit = choisir), pastilles d'état (vert OK, orange frames manquantes ou plage différente de la version précédente, rouge illisible), dossiers hors nomenclature.
- Changer de projet ou de sous-dossier garde A et B affichés, pour comparer par exemple un plan et un asset. Chaque projet retrouve son dernier sous-dossier, ses éléments dépliés et son filtre. Un projet dont le serveur ne répond pas reste dans la liste, grisé.
- **Sous-dossier libre** (livraisons : OUT, IN…) : chaque dossier, une date en général, montre ses vrais sous-dossiers et tous leurs médias. Les plus récents sont en haut ; une suite de dossiers qui n'en contiennent qu'un seul tient sur une ligne. Une date n'est lue que quand on la déplie : le nombre de médias s'affiche alors, et le filtre de texte cherche aussi dans ses dossiers et médias. L'entonnoir filtre par format (EXR, autres images, MOV, MP4, autres vidéos). Les menus de version de A et B listent les médias de la même date.
- **Bookmarks** : l'étoile au survol d'un shot, d'un asset, d'un département ou d'une version (ou le clic droit) l'ajoute à la section Bookmarks, au-dessus de l'arborescence, commune à tout le projet. Clic : le montrer dans l'arborescence ; double-clic : le lire en A. Un département lit toujours sa dernière version (labo : la plate par défaut). La section se replie, et disparaît quand elle est vide.
- **Bookmarks de médias déposés** : un fichier ou un dossier d'images déposé dans le lecteur, venant d'ailleurs que du projet, apparaît tout seul sous les bookmarks, marqué « déposé », tant qu'il est en A ou B ; son étoile le garde. Déposer un média sur le navigateur l'ajoute directement aux bookmarks, sans changer A ni B. Il est ensuite marqué « externe », avec son chemin au survol : double-clic pour le lire en A, Ctrl+double-clic en B. Seul le chemin est gardé, dans le projet affiché : le fichier n'est pas copié, et un média déplacé ou supprimé est grisé. Un média rangé dans un sous-dossier du projet reçoit un bookmark normal.
- Double-clic : lire en A. **Ctrl+double-clic** : lire en B. Clic droit : lire en A / B, ouvrir le dossier, copier le chemin.
- **Ouvrir avec CheckMate** (clic droit dans l'Explorateur, sur un média ou un dossier, ou dans un dossier) : un média ou un dossier d'images s'ouvre en A, comme s'il était déposé sur la fenêtre. Deux médias sélectionnés ensemble s'ouvrent en A et B. Sur un média, **Ouvrir en A dans CheckMate** remplace A et garde B, **Ouvrir en B dans CheckMate** le compare à A (comme un dépôt sur le cadre A ou B). Si CheckMate est déjà ouvert, le fichier s'ouvre dans cette fenêtre, ramenée au premier plan (une autre installation ou un build de dev a sa propre fenêtre ; lancer CheckMate sans fichier ouvre toujours une nouvelle fenêtre). Même chose en ligne de commande : `CheckMate.exe [--a | --b] <chemin> [<second chemin>]` (deux chemins : A et B). Sous Windows 11, l'entrée est sous **Afficher d'autres options**. S'active ou se retire à l'installation ou dans Réglages > Général > **Explorateur**.
- **.mov / .mp4 avec CheckMate** (Windows, désactivé par défaut) : Réglages > Général > **Explorateur** > **Proposer CheckMate pour ouvrir les .mov et .mp4** ajoute CheckMate dans « Ouvrir avec » et dans les applications par défaut de Windows ; **Ouvrir les applications par défaut de Windows…** permet ensuite de le choisir (Windows demande de confirmer, une application ne peut pas se mettre par défaut toute seule). Un double-clic sur un .mov / .mp4 l'ouvre alors dans CheckMate. Décocher l'option, ou désinstaller, rend les fichiers au choix de Windows.
- Roto chargée en A : la plate (labo) est mise en B en superposition ; paint : plate en B en split.
- Comparaison A/B : A, B, côte à côte, split (ligne pivotable : glisser la ligne, la poignée jaune la tourne, Maj = pas de 15°), différence (gain), superposition (matte coloré, + contour, contour seul, découpe, alpha seul, fondu ; canaux R V B A au choix).
- **Clic droit dans le viewer** : adapter à la fenêtre, zoom 100 % / 200 %, puis, pour le média sous la souris, l'ajouter aux bookmarks ou l'en retirer, ouvrir son dossier, copier son chemin. En différence et en superposition, le menu liste A et B. Glisser avec le bouton droit déplace toujours l'image.

<br clear="right">

![Roto chargée en A, plate mise en B automatiquement : superposition en matte coloré + contour](images/roto-overlay.png)

- Frames manquantes / vides : en rouge dans la barre de temps et à l'écran ; plages manquantes listées dans le bandeau. Une vidéo qui s'arrête bien avant la durée annoncée, parce qu'elle est abîmée ou incomplète, y est signalée aussi. Une image dont le fichier n'a pas pu être lu (serveur injoignable) est relue après 2 secondes, puis de moins en moins souvent (toutes les 30 secondes au plus), sans bloquer la lecture.
- AOV des EXR multi-calques (les AOV de données passent en Raw automatiquement).
- ContactSheet (menu AOV) : toutes les AOV côte à côte à la taille de l'image ; chaque vignette garde le ratio de
  l'image, la grille est centrée et la place restante reste noire.
- Les menus de l'en-tête (version, AOV, entrée, view) qui n'ont qu'un choix l'affichent en simple texte, sans ▼ : EXR
  avec seulement RGBA, shot à une seule version. Le menu revient dès qu'il y a un second choix.
- **Réglages > Barre A-B** choisit les menus affichés dans les en-têtes de A et B : clic sur un menu de la
  liste pour l'afficher ou le masquer (séquence, AOV, Pxl, entrée, view ; le menu de version reste toujours) ;
  les en-têtes de A et B changent aussitôt. **Tout afficher** remet tout. Pratique pour qui ne vérifie que des
  QuickTime. Un menu masqué reste en automatique : la valeur détectée s'applique (colorspace d'après les
  métadonnées, pixel ratio du fichier, view par défaut) et un réglage fait à la main est abandonné.
- Cryptomatte : les calques trouvés dans l'EXR (`CryptoObject`, `CryptoMaterial`, `CryptoAsset`…) apparaissent
  dans le menu AOV après RGBA, marqués `◆ CryptoObject`, et affichent les ID en fausses couleurs (une couleur par ID,
  mélangées selon leur couverture), sans conversion de couleur ; la ContactSheet a une vignette pour chacun. Les
  calques bruts qui les composent (`CryptoObject00`…) sont masqués, dans le menu et la ContactSheet ;
  Réglages > Barre A-B > Cryptomatte les affiche de nouveau. Sur ces vues, la pipette (`P`) donne le nom des objets
  sous le pointeur et leur couverture.
- Views : ACES 2.0 (défaut), **ACES 1.0 - SDR Video** (même rendu que Nuke avec la config ACES 1.3), **sRGB** (écran sRGB : courbe sRGB directe sur les valeurs linéaires, comme la view sRGB de nuke-default), Un-tone-mapped, Video, Raw. Pour comparer avec Nuke, choisir la même Entrée et la même view des deux côtés.
- Pipette (P) : valeur source flottante + valeur affichée. Elle partage son bouton avec les scopes : clic droit (ou maintenir le clic) pour choisir **Pipette** ou **Scopes**, ce qui active la fonction choisie sans couper l'autre ; un clic active ou coupe ensuite la fonction affichée. Le bouton montre la pipette à chaque lancement, et de nouveau quand P l'active.
- Scopes (même bouton que la pipette, clic droit pour les choisir) : fenêtre avec parade RVB, waveform, vecteurscope et histogramme (1, 2 ou 4 panneaux, type choisi dans le menu de chaque panneau, mémorisé). Valeurs affichées (après view et correction couleur), échelle 0-1023, image A (B en mode B), recalculés à chaque nouvelle image par la carte graphique (la lecture n'est pas ralentie). Sur un écran PQ l'échelle est en nits, sur un écran HLG le blanc de référence à 75 % est marqué, et le vecteurscope utilise les coefficients BT.2020 sur les écrans Rec.2020 / Rec.2100. La part de l'image hors de la plage de l'écran (HDR sans tone mapping, couleurs hors gamut), ramenée aux bords dans les tracés, est indiquée au-dessus.
- Outliner Cryptomatte (bouton sous le bouton infos (i), actif quand A ou B a des calques Cryptomatte) : fenêtre listant les
  noms d'objets / matériaux du manifeste du fichier en hiérarchie repliable (chemins coupés sur `/` et `|`), avec la
  couleur de chacun dans la vue en fausses couleurs, triés par nom. Clic sur la flèche d'un groupe (ou double-clic)
  pour le replier, Maj + clic sur la flèche pour replier ou déplier aussi tous ses sous-groupes ; au-delà de 300 noms, les groupes démarrent repliés. **F**
  avec le pointeur sur la fenêtre déplie les groupes qui contiennent les objets sélectionnés et fait défiler la liste
  jusqu'au premier (ailleurs, F adapte toujours l'image au viewer). Un clic sur
  un groupe sélectionne tout ce qu'il contient. Le filtre garde les noms qui contiennent tous les mots tapés (sans
  tenir compte de la casse) et les groupes qui y mènent. La fenêtre liste A (B en mode B) par défaut ; avec A et B chargés, ses boutons **A** et **B** ( un seul à la fois,
  comme la source de l'export ; cachés avec une seule image) choisissent l'image listée, à côté du menu des calques. Quand le viewer montre une
  vue Cryptomatte, le menu de calque de la fenêtre et le menu AOV sont liés (changer l'un change l'autre) ; sinon le
  menu de la fenêtre choisit le calque dont la sélection s'affiche sur le calque montré. Survoler une ligne surligne
  ses objets dans le viewer. Avec la pipette, les lignes sous le pointeur sont entourées, avec leur couverture. Les
  noms viennent du manifeste de la première frame.
- Sélection Cryptomatte : avec la pipette, clic sur un objet pour le sélectionner, Ctrl / Maj + clic pour en ajouter
  ou en retirer un, clic sur le fond pour tout désélectionner. Dans l'outliner, clic sur une ligne pour la
  sélectionner, Ctrl + clic pour l'ajouter ou la retirer, Maj + clic pour sélectionner jusqu'à la dernière ligne
  cliquée (Ctrl + Maj : ajouter la plage). La barre de l'outliner donne le nombre et l'affichage : **Surligner** (le
  reste assombri), **Isoler** (le reste en noir transparent) ou **Matte** (blanc, alpha = couverture). La sélection
  s'affiche sur la vue Cryptomatte ou, tant que l'outliner est ouvert, sur le calque montré (la beauty ou un autre
  AOV du même fichier) ; la pipette y nomme alors aussi les objets. Elle est décodée dans chaque frame (en arrière-plan, l'image précédente reste affichée en attendant), s'applique à A et B
  quand ils montrent le même calque, et en Isoler ou Matte la vue sert de matte roto pour la superposition A / B.
  **Copier les noms** copie les noms sélectionnés (séparés par des virgules, comme la matte list de Nuke) ;
  **Désélectionner** vide la sélection.
- Zébras (bouton sous la pipette / les scopes) : montrent où l'image a perdu de l'information par rapport à son colorspace d'entrée, c'est-à-dire les composantes écrêtées à ses bornes (valeurs du fichier, avant conversion) : 0 et 1 pour un espace vidéo (sRGB, Rec.709…) et pour tout fichier 8 bits ou vidéo ; du noir (code du linéaire 0) à 1 pour un log caméra ; de 0,0729 à 1,468 pour l'ACEScct ; de 0 au maximum du flottant half (65504) pour un EXR linéaire (ACEScg, ACES2065-1…). Hautes lumières en bandes blanches, noirs en bandes cyan inclinées dans l'autre sens. La correction couleur ne les change pas. Clic droit sur le bouton : cases « Hautes lumières écrêtées » et « Noirs écrêtés » (cochées par défaut), et aplats fuchsia (hautes lumières) et cyan (noirs) à la place des bandes. Sans effet en mode différence.
- Masque de recadrage (bouton sous les zébras, M) : aperçu du plan recadré à un autre format. L'image hors du plus grand cadre du ratio choisi est couverte par le masque, un trait fin marque le cadre et son ratio s'affiche dans son coin bas droit, suivi du zoom du cadre en ambre quand il dépasse 100 % (« 4:5 ×1.5 »). Clic droit sur le bouton : ratio (16:9, 9:16, 1:1, 4:5, 4:3, 2.39:1, 1.85:1 ou un ratio libre à saisir), la couleur du masque (pastilles, la dernière étant une couleur personnalisée dont le sélecteur s'ouvre au clic ; noir par défaut) et son opacité (50 % par défaut ; 0 % : trait seul, 100 % : couleur pleine), le zoom du cadre (100 % = plus grand cadre du ratio, jusqu'à 400 % pour un recadrage plus serré) et « Recentrer le cadre ». Maj+glisser dans l'image déplace le cadre (horizontalement pour un cadre plus étroit que l'image, verticalement pour un cadre plus large, dans les deux sens une fois zoomé), Maj+molette le zoome, Maj+double-clic le recentre à 100 %. La position et le zoom sont gardés par shot et par ratio, pour toutes les versions et tous les formats du shot (EXR, JPG, MP4, MOV…) ; hors projet, le shot est le nom du fichier sans version, numéro de frame ni extension. Fonctionne en A, B, split, différence et superposition, pas en côte à côte (bouton grisé). Les copies dans le presse-papier l'incluent. L'export vidéo propose trois choix sous « Masque de recadrage » : l'ignorer, incruster le masque dans l'image entière (par défaut), ou recadrer au ratio : le fichier ne contient alors que le cadre, avec le décalage et le zoom du viewer, à sa taille en pixels source (Moitié et Personnalisée la suivent) ; le recadrage ne concerne qu'un seul média, A ou B seul : avec A + B, le masque incrusté est utilisé à la place. Le PDF de review (case à côté du fond des pages dans l'aperçu, aussi dans Réglages > Annotation > Export de la review) l'inclut sauf si elle est décochée.
- Correction couleur (bouton au-dessus de la pipette, encoche de menu) : un clic, un clic droit ou un appui long ouvre le menu **Correction…**, **Niveaux…**, **Courbes…** — chacun ouvre sa fenêtre flottante et active son outil — et **Tout réinitialiser** (les trois outils d'un coup). Le bouton n'est allumé que si un outil est actif et modifie l'image ; un point vert dans le menu signale un outil actif aux réglages non neutres. Chaque fenêtre a son propre interrupteur ON / OFF (réglages gardés quand il est sur OFF ; coupé à chaque lancement, valeurs mémorisées), « Appliquer à » A / B quand un média est chargé en B (commun aux trois outils ; sans B les outils s'appliquent à A) et « Réinitialiser tout » pour cet outil. Suivie par Ctrl+C, les scopes et la pipette ; case dans l'export vidéo. Les histogrammes des fenêtres Niveaux et Courbes ne sont pas recalculés pendant la lecture (l'image elle-même est corrigée par la carte graphique).
  - Correction : saturation, contraste (pivot 0,18), gamma, gain, offset, teinte vert ↔ magenta, appliqués aux valeurs linéaires d'entrée avant la conversion écran. Un bouton par ligne remet ce réglage seul par défaut.
  - Niveaux (façon Photoshop) : histogramme de l'image affichée (A, B en mode B), point noir, tons moyens (gamma) et point blanc d'entrée, noir et blanc de sortie, pour RVB ou un canal (R, V, B : appliqués avant RVB). Les fenêtres Niveaux et Courbes se redimensionnent (histogramme et graphe suivent). **Auto** (en bas à gauche) place les points noir et blanc aux bornes de l'histogramme (0,1 % ignoré à chaque bout, fonds infinis des AOV exclus) et remet les tons moyens au centre (gamma 1), une fois, sur la frame courante. Les valeurs sont les vraies valeurs affichées, pas du 0–255 : sur une AOV affichée en Raw (depth, position…) l'histogramme couvre sa plage, et Auto transforme une passe de depth de 0 à 5000 en dégradé de gris lisible.
  - Courbes : courbe lisse (sans dépassement) sur l'histogramme des valeurs après les niveaux, de 0 à 1, pour RVB ou un canal. Clic pour ajouter un point, glisser pour le déplacer, le glisser hors du graphe ou Suppr pour le retirer ; champs Entrée / Sortie du point sélectionné. Sur une passe de depth, passer d'abord par Auto dans les Niveaux pour la ramener entre 0 et 1.
  - Niveaux et courbes portent sur les valeurs affichées (après la view, avant le passage à l'écran), dans cet ordre : correction, niveaux, courbes. Les mêmes réglages s'appliquent à tous les calques et AOV.

  ![Correction couleur : saturation, contraste, gamma, gain, offset, teinte, appliqués à A et / ou B](images/color-correction.png)

- Formats d'image : EXR, TIFF (8/16 bits, flottant), JPEG, PNG, WebP, HDR (Radiance, lu comme du linéaire Rec.709).
- Annotations par frame (main levée ; rectangle, ellipse, flèche et texte réunis dans un bouton : clic long ou clic droit pour choisir ; gomme (X) en dessous : glisser sur des tracés les efface entièrement, Annuler les rétablit ; pastille : couleur et épaisseur du trait ; bouton **…** : annuler, masquer les annotations, frame annotée précédente / suivante, effacer celles de cette frame ou toutes celles de la version (dans Assemble, du montage), après confirmation), les dessins d'une frame forment une note de review, note générale par version, export de la review en PDF (voir plus bas). Dans la timeline, chaque note est une barre jaune sur ses frames (les notes qui se chevauchent s'empilent) ; le survol montre son texte, le clic va à la note et la sélectionne dans le panneau. Le panneau des notes a une carte par note : première et dernière frames (clic sur un champ pour taper une frame, ou glisser), champ de commentaire, bouton de suppression. Dessiner une nouvelle note met le clavier dans son champ de commentaire (Échap ou un clic ailleurs pour en sortir) ; **+ Note** ajoute un commentaire sans dessin sur la frame courante. Une note est désélectionnée dès que la frame courante sort de sa plage ; panneau Notes affiché, aller sur une frame d'une note la sélectionne. Images de référence : l'icône trombone sur la ligne de titre de la note, à gauche de la case de suppression (X) (ou glisser-déposer des images sur sa carte) ; miniatures sur la carte, clic pour agrandir, clic droit pour retirer. Elles sont copiées dans le dossier utilisateur (réduites à 2048 px). Pendant le dessin, le curseur est une croix blanche cernée de sombre avec un point de la couleur du trait, visible sur une image sombre comme claire. Pour qu'une note dure plusieurs frames, étirer le bord gauche ou droit de sa barre dans la timeline (le curseur devient une double flèche) ; ses dessins s'affichent sur toutes les frames de la plage. Un fichier ouvert hors du navigateur (glisser-déposer, Fichier > Ouvrir) a ses propres annotations, même s'il est rangé dans le même dossier qu'un autre. En côte à côte, chaque moitié a ses propres annotations : ce qui est dessiné sur B reste sur B (et ne s'affiche qu'en côte à côte).

  ![Annotations sur la frame 1009 et note de la version ; notes listées à droite](images/annotations.png)

- Barre de lecture, de gauche à droite : cadence, vitesse de lecture, plage In / Out, détection des plans, frame active, les cinq boutons de lecture au centre, mode de lecture, puis le son (joué sur la sortie choisie dans Windows, même quand elle change) et le cache à droite. La vitesse de lecture mesurée s'affiche en bas à droite de l'image (H la masque avec les autres infos à l'écran).
- Vidéos : un saut dans la timeline décode d'abord l'image à cet endroit, puis la mise en cache continue à partir de là. Pendant un glissé à travers des images pas encore en cache, l'image clé la plus proche du fichier s'affiche (l'image peut avancer par paliers si le fichier a peu d'images clés), remplacée par l'image exacte dès que la tête de lecture s'arrête. La pipette et les scopes ne lisent que l'image exacte.
- **Vitesse de lecture** (champ à droite de la cadence) : toute valeur de 1 à 1000 % de la cadence, 33 % par exemple ; cliquer pour la taper, glisser pour la changer, clic droit pour revenir à 100 %. Un clic droit sur la cadence remet celle inscrite dans le média (vidéo, ou EXR avec un attribut `framesPerSecond`), appliquée aussi à son chargement ; 25 s'il n'en a pas. A donne la cadence (B si A n'en a pas) et B est lu image par image avec lui : si les deux diffèrent, le champ passe en orange et son infobulle donne les deux. La vitesse revient à 100 % à chaque chargement de média, en A ou en B. Le son est coupé à toute autre vitesse. Au-delà de 100 %, avec « attendre le cache » coché, des images déjà en cache sont sautées quand l'écran ne peut pas toutes les montrer, et la lecture attend toujours celles qui ne sont pas chargées.
- **Lecture inversée** : clic droit sur le bouton de lecture, ou `J` : son triangle se retourne, et la lecture va en arrière jusqu'au prochain changement. Cela ne lance jamais la lecture, et ne l'arrête pas non plus. Le cache charge alors d'abord les images qui précèdent la tête de lecture. Retour en avant à chaque chargement de média. Le son est coupé. Dans une vidéo plus longue que le cache, la lecture peut marquer des pauses le temps de décoder ses images.
- **In / Out** : les touches `I` et `O` posent les points d'entrée et de sortie ; leurs champs apparaissent alors à droite de la cadence et disparaissent avec la plage. Cliquer dans un champ pour taper un numéro de frame, glisser pour le changer, le vider pour enlever ce point ; ✕ efface les deux. Un numéro hors du média est ramené à sa première ou dernière frame.
- Mode de lecture (bouton icône à droite des boutons de lecture) : affiche le mode en cours, un clic ouvre les trois icônes : pas de boucle (arrêt à la fin), boucle, ping-pong (aller-retour). Mémorisé.
- Détection des plans (bouton à droite de In / Out, ou de la cadence sans plage ; vidéos seulement : grisé pour les séquences d'images) : analyse le montage en A (ou en B quand A n'est pas une vidéo ; quand A et B sont deux vidéos, clic droit sur le bouton pour choisir A ou B, A par défaut) en arrière-plan et pose une petite encoche sur la barre de cache de la timeline à chaque changement de plan (un trait sous le bouton montre l'avancement ; clic pour annuler). Le bouton s'allume alors. En se baladant dans la timeline, le curseur s'aimante à une encoche proche (Alt maintenu pour le déplacer librement). Glisser une encoche pour la déplacer, clic droit dessus pour la supprimer, double-clic sur la timeline pour en ajouter une. Un nouveau clic sur le bouton masque ou réaffiche les encoches ; clic droit sur le bouton pour relancer l'analyse ou supprimer toutes les encoches. Les encoches sont enregistrées avec les notes de la vidéo.
- Export vidéo (MP4 H.264, ProRes) : source A, B ou A + B dans le mode de comparaison choisi, taille (originale, moitié, personnalisée). Son : copie de la piste source sans recompression quand le format l'accepte, sinon AAC / MP3 / PCM ; en A + B, choix de la bande son de A ou de B.
 Le ProRes est encodé en 10 bits à partir d'images 16 bits. Une taille plus petite que l'originale fait la moyenne de tous les pixels, comme le viewer dézoomé.
 La vidéo prend son nom définitif une fois finie : un export raté ou annulé laisse intact un ancien fichier du même nom. Les images qui n'ont pas pu être lues (noires dans la vidéo) sont listées à la fin.

  ![Fenêtre d'export vidéo : aperçu, plage, taille, cadence, format, incrustations, couleur, son](images/export-video.png)

- Session : le dernier shot / version / mode / frame sont rouverts au lancement.
- Cache > Diagnostic de vitesse : mesure réseau / décodage pour trouver ce qui limite.
- Mises à jour : voir ci-dessous.
- Config couleur : voir ci-dessous.

## Assemble

Le menu en haut à droite passe de **Compare** (A / B) à **Assemble**, qui lit des shots les uns après les autres.
Chacun garde ce qu'il avait d'ouvert ; CheckMate démarre sur le dernier utilisé. Il y a un montage par projet,
enregistré tout seul.

**Ajouter des shots.** Glissez un shot ou une version du navigateur dans la timeline (Ctrl + clic ou Maj + clic pour
choisir plusieurs shots) : un trait montre où il se place. Entre deux shots, les suivants se décalent ; tenez Ctrl pour
les laisser en place. Le clic droit du navigateur fait la même chose (après ou avant le shot actuel, à la fin), et un
montage vide propose d'assembler tous les shots de la liste. Un shot est ajouté dans sa dernière version de compositing
s'il en a une, sinon de lighting, sinon d'un autre département. Son format est la séquence JPEG, sinon le MOV ou le MP4,
sinon les autres (PNG, EXR…).

**Cuts.** La barre au-dessus de l'image montre le shot sous la tête de lecture : sa version, sa première et sa dernière
image, son **cut in** et son **cut out**. Sans cut, tout le média est utilisé et le shot affiche **Cut à définir**.
Tapez les frames, ou utilisez **Poignées** pour donner un nombre d'images à
laisser de chaque côté, pour ce shot ou pour tous ceux de la timeline.

**Timeline.** Le triangle à sa gauche passe d'une piste à deux : un shot sur deux va sur la seconde et les poignées
apparaissent aux deux bouts. Ctrl + molette, ou les boutons à droite, zooment ; le bouton du milieu de la
souris déplace la timeline, aussi au-delà de ses bords. Elle compte toujours en frames : le bouton **TC** ne change que
le texte sur l'image. La plage In / Out est une bande grise sur sa règle. Trois menus sur chaque bloc choisissent son **département** (la dernière version est prise),
sa **version** et son **format** ; le shot garde sa place. Un fichier déposé depuis l'explorateur n'en a pas. Sur un bloc étroit, un point remplace « Cut à
définir ». Quand deux shots se chevauchent, le suivant est affiché ; un trou est noir : clic droit dessus pour
**supprimer et raccorder**. Outils :

| Outil | Action |
|---|---|
| Sélection | déplacer les shots sélectionnés, étirer leurs bords |
| Déplacer avec les suivants | déplacer un shot et tous ceux qui suivent |
| Trim | changer le cut in ou le cut out ; un second clic choisit si les shots suivants se décalent |
| Roll | déplacer la coupe entre deux shots |
| Slip | montrer d'autres images du média, à la même place et pour la même durée |
| Vitesse | étirer le shot : il garde son début et change de durée, les autres ne bougent pas ; une vitesse négative le lit à l'envers |
| Position et échelle | un cadre entoure l'image dans le viewer : glisser dedans la déplace, glisser un coin change son échelle |

**Plusieurs shots** se sélectionnent en traçant un rectangle depuis un endroit vide (ou de n'importe où, avec Ctrl ou Maj
enfoncé), par Ctrl + clic un par un, par Maj + clic jusqu'à un shot, ou par Ctrl+A. Ils se déplacent ensemble ; les retirer
ou les lire à l'envers vaut pour tous.

L'**aimant** (N) cale sur les coupes ; Alt fait l'inverse le temps d'un geste. Double-cliquez sur un shot pour ses
**réglages** (position, échelle, slip, vitesse) : ils s'ouvrent juste au-dessus et se déplacent. Un shot se lit **à l'envers**, sans son, avec une vitesse négative (-100 %), tapée là ou par **Lire à l'envers** dans son menu du clic droit. Clic droit pour l'ouvrir
dans Compare, le retrouver dans le navigateur, changer son département, sa version ou son format, le retirer (et refermer le trou) ou ouvrir son dossier.

**Notes** : le panneau liste celles de tout le montage, dans son ordre et en frames de la timeline, avec le shot de
chacune. Dans la timeline, chaque note est une barre jaune au-dessus des shots ; le clic va à la note. Une note sur un seul
shot est une note de sa version, visible aussi dans Compare. Pour qu'elle couvre **plusieurs shots**, étirer un bord de sa
barre ou taper ses frames dans le panneau : elle appartient alors au montage, s'affiche avec ses dessins sur tous ces shots,
et ses bords suivent les images où ils ont été posés quand le montage change. Ramenée sur un seul shot, elle redevient une
note de sa version. Les remarques générales en haut du panneau sont celles du montage. L'**export PDF** prend toutes les notes du
montage, dans l'ordre de la timeline : pour chacune, ses frames et son timecode dans le montage, ses shots, et sa première
image avec ses dessins (l'image du shot, sans sa position ni son échelle).

**Export.** Le bouton d'export fait **une seule vidéo de tout le montage**, exactement ce que lit la timeline : cuts, slip,
vitesse et lecture à l'envers, position et échelle, le shot suivant quand deux se chevauchent, du noir dans les trous. La
fenêtre est celle de Compare, avec :

- **Plage** : tout le montage ou ses points In / Out, en frames de la timeline (ses coupes sont marquées sur la barre).
- **Taille** : la plus fréquente des shots, sa moitié, 1080p ou personnalisée. Un shot d'une autre taille est ajusté au
  cadre, jamais déformé ; le cadrage est celui du viewer, avec du noir autour si la sortie a un autre ratio.
- **Incruster** : **shot, département, version, extension** du shot affiché, en haut à gauche (coché par défaut), et le
  **timecode** du montage avec, dessous, la frame du shot et la position dans le shot, en haut à droite. Les dessins des
  notes, la correction couleur et le masque de recadrage sont proposés quand il y en a ; le masque garde la position et
  le zoom réglés pour chaque shot.

La vidéo est muette pour le moment. Le montage peut être modifié pendant l'export : la vidéo est celle du moment où il a
commencé. Un shot dont le média est illisible est annoncé dans la fenêtre, et les images qui n'ont pas pu être lues (noires
dans la vidéo) sont listées à la fin avec leur shot.

Pas encore disponible : importer un montage (XML), le son dans son export, les modes de comparaison.

## Config couleur

**Réglages > Général > Config couleur** choisit d'où viennent les Entrées, Écrans et Views :

- **Intégrée** (par défaut) : config ACES studio (ACES 2.0) fournie par OpenColorIO (`ocio://studio-config-latest`),
  plus la view « ACES 1.0 - SDR Video » (config ACES 1.3 d'OCIO, comme Nuke) et la view directe « sRGB ».
- **Variable d'environnement OCIO** : le fichier désigné par `OCIO` (valeur affichée à côté).
- **Fichier .ocio** : chemin d'un `config.ocio` (bouton Parcourir… sous Windows), ou une config intégrée à
  OpenColorIO comme `ocio://studio-config-latest` ou `ocio://cg-config-latest`.

Le choix est pris en compte **au lancement suivant**. La ligne « En cours » indique la config utilisée ; si la
config choisie ne se charge pas (fichier absent, erreur dans la config, variable non définie), CheckMate garde la
config intégrée et affiche l'erreur en rouge.

OpenColorIO lit la config au lancement (environ 0,3 s pour la config ACES) puis chaque conversion est
échantillonnée : OCIO ne tourne pas pendant la lecture, qui reste aussi fluide. Les views « matrice + courbe »
(Un-tone-mapped, Video…) sont calculées exactement ; les autres (rendus ACES, LUT) passent par une LUT 3D
65×65×65, préparée en fond au lancement (environ 1 s). Les entrées qui ne se ramènent pas à « courbe puis
matrice » (LUT 3D caméra, ADX, ACEScc, HLG…) ont leur propre LUT, calculée au premier affichage (environ 50 ms) ;
pour elles, la correction couleur porte sur la réponse neutre de l'entrée (valeur approchée).

### Entrée couleur d'un fichier

Dans l'ordre : métadonnées du fichier (EXR : `colorSpace`, `oiio:ColorSpace`…), **règles de fichiers de la
config** (`file_rules` : motif sur le nom, extension), conteneur ACES, primaires d'un EXR, courbe et primaires
d'une vidéo (PQ, HLG, sRGB, BT.709, linéaire ; Rec.2020 ou P3 quand la config a la variante), puis le défaut du
type de fichier. Une règle « Default » seule ne compte pas. La raison du choix est affichée à côté de l'entrée.

## Mises à jour

CheckMate cherche une nouvelle version sur GitHub au lancement (tâche de fond, rien n'est installé sans le
demander). S'il en trouve une, un bouton **CheckMate X.Y.Z disponible** apparaît à droite de la barre de menus.
**Aide > Rechercher une mise à jour…** ouvre la même fenêtre : notes de version, **Télécharger**, puis
**Installer et redémarrer** (CheckMate se ferme, l'installateur remplace les fichiers en silencieux et le relance ;
la session et les réglages sont conservés). Seule une copie posée par l'installateur peut se mettre à jour ainsi.

Aucun compte ni jeton GitHub n'est nécessaire : le dépôt est public. Sans jeton, GitHub accepte 60 requêtes par
heure et par adresse IP ; dans un studio dont tous les postes sortent par la même adresse, la recherche peut être
refusée pendant une heure (« GitHub limite les requêtes… ») : réessayer plus tard. Le jeton qu'avaient saisi les
versions 0.5.2 et 0.5.3 est effacé du Gestionnaire d'identification de Windows au lancement ; il peut aussi être
révoqué sur GitHub.

Réglages > Général > Écran : **Synchronisation verticale (VSync)**, activée par défaut (pas de déchirure).
Désactivée, l'interface et le trait à main levée réagissent plus vite, mais l'image peut se déchirer pendant la
lecture ; prise en compte au prochain lancement. Activée, l'interface n'attend déjà plus qu'une image hors
lecture (deux pendant la lecture, pour la fluidité).

Les fenêtres flottantes (Réglages, Export vidéo, Scopes, Cryptomatte, Raccourcis clavier, Mise à jour, Builds de
dev, aperçu de la review, image de référence, messages comme À propos ou le diagnostic de vitesse, petites boîtes de
dialogue) s'ouvrent dans des fenêtres à part : elles se déplacent hors de la fenêtre CheckMate (par exemple sur un
second écran) par leur barre de titre, se redimensionnent par leurs bords (les boîtes de dialogue s'ajustent à leur
contenu) et restent au-dessus de la fenêtre principale. Pendant la session, chacune se rouvre là où elle a été
laissée (boîtes de dialogue : au centre).

Réglages > Général > Mises à jour : recherche au lancement (activée par défaut) et **Proposer aussi les
préversions (bêta)** (versions `X.Y.Z-beta.N`, publiées avant la version finale).

### Builds de dev

**Aide > Builds de dev…** liste le build Windows de **main** (le dernier code fusionné, pas encore publié ;
toujours en tête) et les PR en cours qui en ont un (étiquette `dev-build` sur GitHub) : branche, numéro de PR,
commit, date. **Télécharger et lancer** ouvre ce build **à côté** de la version
installée, qui n'est pas modifiée ; la copie reste sur le poste (`%LOCALAPPDATA%\CheckMate\dev\`) pour les
lancements suivants. Si la PR a reçu un build plus récent, **Mettre à jour et lancer** le remplace. La corbeille
retire la copie. Un build de dev affiche sa branche et son commit dans le titre de la fenêtre et dans À propos.
Il partage les réglages et les annotations avec la version installée : il peut les modifier.

## Projets et modèles

Tout se gère dans **Réglages > Projets** ; le navigateur sert seulement à choisir. Un projet a un nom, une racine et des
**sous-dossiers** (au départ `shots` et `assets`), chacun avec son onglet et ses propres réglages :

- **Chemin d'un département** depuis la racine, avec `{shot}` et `{dept}` : `WORK/shots/{shot}/images/{dept}`, `WORK/assets/{asset}/images/{dept}`… `{shot}` s'appelle `{asset}` dans le sous-dossier `assets` et `{nom}` dans ceux que vous ajoutez. Un sous-dossier peut aussi être en dehors de `WORK`.
- **Nom des versions** avec `{shot}` `{dept}` `{branch}` `{ver}` : `{shot}-{dept}-{branch}_v{ver}` (défaut), `{shot}_{dept}_v{ver}`… « _v » accepte aussi « -v » (signalé en orange). **Tester un nom**, juste en dessous, montre ce que CheckMate lit dans un nom de version.
- **Niveaux lus** : sous-dossiers lus dans une version (1 pour lire `v003/jpg/`).
- **Départements** (ordre d'affichage) : nom affiché, dossier, code utilisé dans les noms, organisation (Standard ; Sous-dossiers flat/graded… et noms libres ; Libre comme ia), rôle (Plate, Roto, Paint : la plate est mise en B automatiquement), Entrée couleur par défaut (ex. Raw pour la roto), QuickTime en vrac (motion), nomenclature propre au département.
- **Plates et formats** (replié, sous les départements) : plate par défaut (ordre des sous-dossiers : graded, (racine), flat…), **extensions** d'images / vidéos et format préféré.

![Réglages > Projets : projet, modèle, onglets des sous-dossiers, nomenclature et départements](images/project-settings.png)

Le menu **Organisation**, à droite du nom du sous-dossier, est sur **Par départements**. Sur **Libre**, le sous-dossier se lit sans nomenclature ni départements, comme un dossier `OUT` rangé par dates :

- **Chemin** depuis la racine (`OUT`) : chaque dossier qu'il contient devient une ligne du navigateur, avec les médias trouvés à tous les niveaux. Un média posé directement dans `OUT`, hors d'un dossier, n'est pas affiché.
- **Ordre** : dates récentes en haut, d'après le nom des dossiers (`261205`, `2026-12-05`… ; ceux qui ne commencent pas par un chiffre viennent après), ou de A à Z.
- **Niveaux lus** : sous-dossiers lus dans chaque dossier (6 par défaut).
- Des images nommées par plan (`sh_0010.jpg`, `sh_0020.jpg`…, toujours de 10 en 10) sont des images seules, pas une séquence.

- **Nouveau…** demande la racine, le nom et un modèle de départ. **Dupliquer…** reprend les réglages d'un projet : il ne reste que le nom et la racine à changer. **Supprimer** retire le projet de la liste, jamais ses fichiers.
- **+**, à droite des onglets, crée un sous-dossier avec les réglages d'un sous-dossier existant, ou un sous-dossier **Libre** ; **✕** retire un sous-dossier, après confirmation (ses bookmarks partent avec lui, jamais ses fichiers). Glisser un onglet change l'ordre du menu du navigateur.
- **Appliquer** enregistre les changements et relit le projet.
- Un **modèle** garde les réglages de tous les sous-dossiers, sans nom ni racine, pour créer d'autres projets : **Enregistrer comme modèle…**, et **Modèles…**, la liste des modèles, pour appliquer, exporter, renommer ou supprimer chacun, ou en importer un (les anciens profils pipeline sont acceptés). Le bouton à gauche d'un modèle en fait celui proposé d'abord dans **Nouveau…**. Changer un modèle ne change pas les projets déjà créés.
- Le modèle fourni, « CheckMate », ne se modifie pas : shots avec animation, compositing, edit_cut (libre), flame, fx, ia (libre), labo, lighting, motion, paint, roto ; assets sans edit_cut, labo, paint ni roto ; OUT (libre, dates récentes en haut). Un projet sans dossier `OUT` garde l'entrée dans le menu du navigateur, avec un message.
- Le **?** à côté de **Modèles…** propose le départ le plus rapide : exporter un modèle, le donner à une IA avec l'arborescence de votre projet, puis importer celui qu'elle écrit.

Les projets sont propres à chaque utilisateur, enregistrés dès qu'ils changent et retrouvés au lancement, même si le
serveur ne répond pas. CheckMate n'écrit rien dans le dossier du projet : pour partager des réglages, exportez un modèle.
Un fichier `checkmate_pipeline.json` laissé à la racine par une ancienne version est proposé comme modèle de départ
quand on crée un projet sur cette racine.

**En venant d'une ancienne version**, le chemin et le profil utilisés deviennent le premier projet, et les autres
profils des modèles. Un profil « CheckMate » modifié est gardé comme modèle « CheckMate (modifié) ».

## Raccourcis

| Touche | Action |
|---|---|
| Espace | lecture / pause |
| J, clic droit sur lecture | inverser le sens de lecture |
| ← → (Maj : ×10) | frame précédente / suivante |
| Début / Fin | première / dernière frame |
| I / O, Alt+X | point d'entrée / sortie de la boucle, effacer (une vidéo plus longue que le cache n'est mise en cache qu'entre les deux) |
| Molette | zoom sous la souris (Réglages > Général > Écran > **Recentrer l'image en dézoomant** : le dézoom ramène l'image vers le centre en douceur : elle commence à glisser doucement à l'approche de la taille de la fenêtre et se pose au centre, sans à-coup, quand elle y tient) |
| Clic milieu / Alt+clic / glisser | déplacer l'image |
| Clic droit | menu du viewer : zoom, bookmark, dossier et chemin du média |
| F, double-clic | adapter à la fenêtre |
| 1 / 2 | zoom 100 % / 200 % |
| Ctrl+1…6 | A, B, côte à côte, split, différence, superposition |
| ↑ / ↓ | version B suivante / précédente |
| E R W D T | ellipse, rectangle, flèche, main levée, texte (Échap : naviguer) |
| A | canaux : RVB → A → damier pour visualiser A → RVB |
| M | masque de recadrage : afficher / masquer (Maj+glisser : déplacer le cadre, Maj+molette : le zoomer, Maj+double-clic : recentrer) |
| Ctrl+Z | annuler la dernière annotation |
| **Assemble** : ↑ / ↓ | shot précédent / suivant |
| Alt+1…7 | outils : sélection, déplacer avec les suivants, trim, roll, slip, vitesse, position et échelle |
| N | aimant |
| Ctrl+A | sélectionner tous les shots |
| Suppr | retirer les shots sélectionnés |
| Ctrl+Z, Ctrl+Y ou Ctrl+Maj+Z | annuler (quand aucun outil de dessin n'est actif), rétablir un changement du montage |
| Ctrl+C | copier le viewport tel qu'affiché, zoom et cadrage compris, dans le presse-papiers (pas dans un champ texte) |
| Ctrl+Maj+C | copier l'image affichée à 100 %, entière, sans tenir compte du zoom (annotations, n° de frame, mode de comparaison) |
| [ / ] | frame annotée précédente / suivante |
| P | pipette |
| H | infos à l'écran : sans infos des plates → tout masqué → tout affiché |
| Ctrl+F | viewer en plein écran : seule l'image reste, raccourcis actifs ; Ctrl+F, Échap ou le bouton en haut à droite pour en sortir ; le curseur de la souris disparaît en fondu après 1 s sans bouger et revient en fondu dès qu'on la bouge |
| Ctrl+glisser (plein écran) | se balader dans le plan vers la gauche / la droite, en butée sur la première et la dernière frame (pas de boucle) ; une timeline simplifiée apparaît en fondu en bas au centre et disparaît après 1 s sans bouger ou à la reprise de la lecture |
| Ctrl+, | réglages |

**Export de la review** (panneau des notes, **Visualiser / Exporter PDF**, ou **PDF** dans un panneau étroit, à côté de + Note, affiché quand la version a des notes : il montre d'abord les pages, avec, en haut de sa fenêtre, le nombre de pages à gauche, le zoom (−, pourcentage : clic pour 100 %, +) au milieu, le fond Clair / Sombre et Export à droite ; un clic sur une ligne de la liste des notes mène à cette note ; la refermer et la rouvrir pour voir des changements faits ensuite ; les pages et l'export se préparent en tâche de fond, avec le nombre de notes traitées, et CheckMate reste utilisable pendant ce temps) : un dossier `review_<version>` avec `<version>_review.pdf` en A4 portrait, titré du nom de la version comme dans le navigateur (avec shot et département) : une page de sommaire (chemin, date, séquence, frames manquantes, version comparée, note générale, liste des notes avec vignette et début du commentaire), puis les notes, juste après la liste sur la même page et deux par page en général (chaque ligne de la liste mène à sa note, dans le PDF aussi) : frames et timecode, capture de sa première frame telle qu'affichée avec ses dessins, commentaire à sa droite (puis dessous s'il est long) avec auteur et date à côté du titre « Commentaire », images de référence réduites pour tenir sur une ou deux lignes (une note ne passe à la page suivante que si sa capture ne tient plus). Un titre sans contenu (pas de commentaire, pas d'image de référence, note générale vide) est omis. Le PDF suit la langue de l'interface. Réglages > Annotation > Export de la review : fond des pages (clair, ou gris foncé avec texte clair), format des images (JPEG par défaut avec sa qualité, ou PNG sans perte) et « exporter aussi les images à côté du PDF ».

Les copies se préparent en tâche de fond : le message indique quand l'image peut être collée. Ce sont des images PNG 8 bits de 5 Mo au plus par défaut, pour se coller dans une messagerie comme Discord : une image plus lourde est réduite jusqu'à passer, le message indique sa taille. Réglages > Annotation > Copie presse-papiers : poids maximum (ou pas de limite) et taille maximum (plus grand côté).

## Données enregistrées sur le poste

Tout est dans `%APPDATA%\CheckMate\`, sauf les builds de dev téléchargés (rien sur le serveur du projet) :

| Élément | Emplacement |
|---|---|
| Réglages, disposition, session | `settings.json` |
| Annotations, notes, encoches de changement de plan et images de référence | `annotations\` (images dans `annotations\attachments\`) |
| Projets, leurs réglages et leurs bookmarks | `projects.json` |
| Montages d'Assemble, un par projet | `assemblies\` |
| Modèles de projet | `pipelines\` |
| Journal des erreurs / plantages | `checkmate.log`, `crash.log` |
| Builds de dev téléchargés | `%LOCALAPPDATA%\CheckMate\dev\` |

Plusieurs fenêtres de CheckMate peuvent être ouvertes en même temps : chacune n'enregistre que ce qu'elle a changé, donc les notes, projets et réglages des autres restent. Les projets et réglages changés dans une autre fenêtre apparaissent au prochain lancement ; ses notes apparaissent ici à la prochaine note enregistrée sur la même version. Un montage d'Assemble ne peut pas être fusionné : la dernière fenêtre qui le change enregistre le sien, et l'autre est gardé à côté (`….other.json.bak`). Un fichier abîmé n'est jamais écrasé : un message le signale et il est gardé sous le nom `….unreadable-<date>.json.bak`.

Réglages > Cache > Annotations : **Ouvrir le dossier de cache des annotations** l'ouvre dans l'Explorateur ; **Vider le cache des annotations…** supprime les notes (commentaires, dessins, note générale), les images de référence et les encoches de la détection des plans de tous les médias. Une confirmation liste d'abord ce qui sera supprimé (nombre de médias, d'images, taille) et propose de garder les notes de la version ouverte dans A (coché par défaut). Les fichiers ne passent pas par la corbeille : exportez d'abord la review en PDF pour en garder une trace.
