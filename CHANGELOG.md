# Journal des modifications

Toutes les modifications visibles de CheckMate, de la plus récente à la plus ancienne.
Format inspiré de [Keep a Changelog](https://keepachangelog.com/fr/1.1.0/) ; numérotation `0.MINEUR.CORRECTIF`
(voir [docs/publication.md](docs/publication.md)).

Chaque PR qui change quelque chose de visible ajoute ses lignes sous **[Non publié]**. À la publication,
le mainteneur renomme cette section en `## [X.Y.Z]` : c'est elle qui sert de notes à la Release GitHub.

## [Non publié]

- **Mises à jour sans jeton GitHub** : le dépôt est public, la recherche et le téléchargement des mises à jour et des builds de dev se font sans compte. Le champ « Jeton GitHub » disparaît des Réglages, et le jeton déjà enregistré est effacé du Gestionnaire d'identification de Windows au lancement (il peut aussi être révoqué sur GitHub).
- **Builds de dev** : ils sont maintenant publiés dans la préversion GitHub « dev-builds » au lieu des artefacts Actions, et restent disponibles tant que la PR est ouverte (plus de limite de 14 jours). Les copies déjà téléchargées se lancent toujours ; « Mettre à jour et lancer » les remplace par le build publié.
- **Pipeline** : le profil par défaut s'appelle désormais **CheckMate** (au lieu de MTC). Un profil MTC déjà
  enregistré est repris automatiquement sous ce nom, avec ses modifications, et reste le profil actif.
- Texte d'exemple du champ racine du navigateur remplacé par un chemin générique.
- Installateur : le dossier `exemples\` ne contient plus qu'un profil pipeline d'exemple (`exemple_autre_studio.json`) ; `profil_pipeline_exemple.json`, qui en était la copie exacte, est retiré.

## [0.5.3]

- **Scopes** : nouveau bouton sous la pipette. Il ouvre une fenêtre façon DaVinci Resolve avec parade RVB, waveform, vecteurscope (cibles à 75 %, ligne des tons chair) et histogramme, sur 1, 2 ou 4 panneaux (menu de chaque panneau pour choisir le scope). Ils lisent l'image affichée (B en mode B, sinon A), après conversion couleur et correction, en niveaux 0-1023.
- Le bouton afficher / masquer les annotations est passé au-dessus du bouton Annuler.
- **Barre d'outils des annotations** : l'outil Texte rejoint le bouton Rectangle / Ellipse / Flèche (clic long ou clic droit pour choisir ; T reste le raccourci). Frame annotée précédente / suivante sur une seule ligne, en deux demi-boutons. Clic droit (ou clic long) sur la corbeille : « Effacer toutes les annotations » de la version, avec sa propre icône et une confirmation (la note et le statut sont gardés). La couleur des annotations se choisit dans une palette de 30 couleurs.
- **Correction couleur** : un petit bouton par ligne remet ce réglage seul à sa valeur par défaut ; le bouton du bas s'appelle « Réinitialiser tout ».
- **Views ACES 1.0 et sRGB** : la view « ACES 1.0 - SDR Video » (celle de Nuke avec la config ACES 1.3) est disponible sur les écrans SDR (sRGB, Display P3, Rec.1886, Gamma 2.2 / 2.6), à côté d'ACES 2.0. Écart mesuré avec OCIO : moins d'un niveau sur 255 pour 99 % des pixels. Nouvelle view « sRGB » sur l'écran sRGB : courbe sRGB appliquée directement aux valeurs linéaires, sans tone mapping ni changement de primaires (view sRGB de la config nuke-default). La view choisie est mémorisée.
- Interface en anglais : la fenêtre de copie après un glisser vers l'Explorateur (« Média à copier », dossier de dépôt) et deux messages restaient en français.

## [0.5.2]

- **Mises à jour depuis l'application** : CheckMate cherche au lancement s'il existe une version plus récente sur GitHub ; si oui, un bouton « ⬆ CheckMate X.Y.Z disponible » apparaît à droite de la barre de menus. La fenêtre Mise à jour montre les notes de version, télécharge l'installateur (empreinte vérifiée) puis, sur « Installer et redémarrer », ferme CheckMate, installe et le relance. Aussi par **Aide > Rechercher une mise à jour…**.
- Le dépôt étant privé, chacun saisit son **jeton GitHub** dans Réglages > Général > Mises à jour (jeton « fine-grained », lecture seule sur le dépôt) ; il est rangé dans le Gestionnaire d'identification de Windows. Dans la même section : recherche au lancement (activée par défaut) et **« Proposer aussi les préversions (bêta) »**.
- **Builds de dev** : **Aide > Builds de dev…** liste les PR qui ont un build Windows (étiquette `dev-build` sur GitHub), avec branche, commit et date. **Télécharger et lancer** ouvre ce build à côté de la version installée, qui n'est pas modifiée ; la copie reste sur le poste pour les fois suivantes. Un build de dev affiche sa branche et son commit dans son titre. Le jeton GitHub doit aussi avoir le droit « Actions : lecture ».
- Installateur : option `/RELAUNCH` (relance CheckMate après l'installation) ; en silencieux, il attend jusqu'à 30 s que CheckMate soit fermé.

## [0.5.1]

- **Viewer en plein écran** : bouton à droite de la barre au-dessus du viewer, ou **Ctrl+F**. La fenêtre passe en plein écran et seule l'image reste affichée (menus, navigateur, notes, barres masqués) ; les raccourcis clavier restent actifs. Pour en sortir : Ctrl+F, Échap, ou le bouton qui apparaît quand la souris approche du haut de l'écran.
- **Zébras** : nouveau bouton sous la pipette. Il marque de bandes animées les zones dont une valeur dépasse 1 (valeur linéaire de l'image, après correction couleur). Clic droit sur le bouton : zébras animés ou aplat de couleur fuchsia.
- **Correction couleur** : nouveau bouton au-dessus de la pipette. Sa fenêtre règle saturation, contraste, gamma, gain, offset et teinte (vert ↔ magenta), sur A, B ou les deux (cases à cocher), avec un bouton Réinitialiser. Bouton éteint : les réglages sont gardés mais plus appliqués ; rallumé, ils reviennent. La copie d'image (Ctrl+C) suit l'affichage, et l'export vidéo propose une case « Appliquer la correction couleur ».
- **Images .hdr** (Radiance) lues comme les autres images, en flottant ; entrée couleur par défaut Linear Rec.709 (sRGB).
- **Pipeline** : nouveau département « edit_cut » (organisation libre : tous ses sous-dossiers sont lus), ajouté aussi au profil MTC déjà enregistré. Au premier lancement, tous les départements sont cochés dans le filtre (flame n'est plus décoché d'office), et un département ajouté au profil arrive coché. Le shot d'exemple de « Tester la nomenclature » est « shot_0120 ».
- **Annotations** : un média déposé à la place de A affichait encore les annotations du média précédent quand les deux venaient du même dossier. Chaque fichier déposé a maintenant ses propres annotations et sa propre note.
- **Ctrl+C** copie l'image affichée dans le presse-papiers (comme le bouton Copier), sauf quand on écrit dans un champ texte.

## [0.5.0]

- **Installateur** : CheckMate est désormais livré sous forme d'installateur, `CheckMate_vX.Y.Z_Setup.exe`, à la place du zip. Il installe pour l'utilisateur seul, sans droits administrateur (`%LOCALAPPDATA%\Programs\CheckMate`), propose un raccourci dans le menu Démarrer et sur le Bureau, met à jour par-dessus une installation existante et se désinstalle depuis « Applications installées ». Réglages, annotations et profils (`%APPDATA%\CheckMate`) sont conservés. Installation silencieuse possible (`/S`, voir le README).
- `CheckMate.bat` et le dossier `source\` ne sont plus livrés (les sources restent jointes à chaque Release GitHub). Une ancienne installation dézippée peut être supprimée après installation : ses réglages sont repris, ils sont dans `%APPDATA%\CheckMate`.
- **Export vidéo, bandes noires** : case « Supprimer les bandes noires en haut et en bas ». CheckMate cherche les lignes entièrement noires en haut et en bas (début, milieu et fin de la plage ; A et B en côte à côte) et réduit la hauteur exportée. Les tailles Moitié et Personnalisée suivent la nouvelle résolution. S'il n'y a pas de bandes dans l'image, un message le dit : le noir autour de l'aperçu n'est pas exporté (l'aperçu a maintenant un liseré qui montre le bord de l'image).
- **Export vidéo, son sans recompression** : « Identique à la source » recopie la piste son telle quelle. Si le format ne l'accepte pas (ex. PCM dans un MP4), l'option est grisée et le son est réencodé.
- **Export vidéo, choix de la bande son** : en A + B, si les deux médias ont du son, on choisit celui de A ou de B.

## [0.4.11]

- **Mode de comparaison conservé** : charger un média en B (Ctrl + double-clic, menu B, flèches ↑ ↓, dépôt sur le cadre B, bouton B) garde le mode en cours, par exemple Différence. Si B avait été retiré ou n'avait pas pu se charger, le mode de comparaison précédent revient au lieu de passer en Split.
- **Ligne d'état** : le cache et la mémoire restent entiers tout à droite même quand la fenêtre est étroite ; ce sont les infos de chargement qui sont raccourcies.

## [0.4.10]

- **Métadonnées** : la fenêtre prend environ 80 % de la hauteur de la fenêtre, avec ascenseur (elle était réduite à 2 ou 3 lignes quand il y avait beaucoup de métadonnées).
- **Touche A** : alterne RVB → A → damier pour visualiser A → RVB.

## [0.4.9]

- **Nouveau logo** (SVG v9), aussi dans l'icône du fichier CheckMate.exe.
- Les boutons R V B A sont remplacés par un **menu déroulant** : RVB, R, V, B, A et **Damier pour visualiser A** (l'image RVB posée sur un damier, comme dans Photoshop, pour voir la transparence). En anglais : RGB, R, G, B, A, « Use checkerboard to visualize A ».
- Le menu revient sur **RVB à chaque lancement**. La touche A bascule toujours entre RVB et A.

## [0.4.8]

- **Fenêtre des raccourcis** déplaçable et redimensionnable (avec défilement). Elle explique aussi le clic long sur les icônes à encoche et le glisser-déposer.
- **Touche A** : bascule entre l'image (RVB) et l'alpha seul. La flèche d'annotation passe sur la touche **W**.
- **Nouvelle icône d'application** (logo SVG fourni, transparence respectée, .ico de 16 à 256 px) et **nouvelle icône d'export vidéo**.
- **Glisser-déposer sur A** : un média déposé sur le cadre A de l'en-tête remplace A et garde B (même logique que le cadre B). Déposé ailleurs, il remplace tout comme avant.

## [0.4.7]

- Les boutons **R V B A** sont regroupés dans une barre de boutons accolés (un seul cadre), séparée des boutons de comparaison par un espace.

## [0.4.6]

- **Glisser-déposer sur B** : un média déposé sur le cadre B de l'en-tête (même vide, « (aucune) ») s'ouvre en B et A reste en place. Pendant le survol, la zone B est mise en évidence. Sans A chargée, le média s'ouvre en A comme avant.
- **Boutons R, V, B, A** au début de la barre de comparaison : n'afficher que les canaux allumés, sur A et B. Un seul canal s'affiche en niveaux de gris ; aucun allumé = image normale.
- **Maj + double-clic** dans le navigateur : remplace A en gardant B (le double-clic simple charge toujours en A et vide B). Aussi dans le menu du clic droit.
- **Icône main** redessinée : contour blanc, dans le style des boutons carré et rond.
- **Flèche** regroupée avec le carré et le rond dans le même bouton (appui long pour choisir ; touche W).
- **Glisser une version à plusieurs médias vers l'Explorateur** : le choix du média se fait maintenant après le lâcher, dans une fenêtre de CheckMate, puis la copie part vers le dossier de l'Explorateur où l'on a lâché (ou le bureau), avec la fenêtre de progression de Windows. Si le dossier n'est pas reconnu, CheckMate demande où copier. Une version à un seul média se glisse comme avant.

## [0.4.5]

- **Titres des fenêtres flottantes** (Réglages, Export vidéo, Raccourcis…) plus lisibles : bandeau de titre plus sombre, texte plus clair et en gras.
- **Export vidéo** :
  - la source se choisit avec deux boutons A et B, comme ceux de la ligne des slots : A seul, B seul, ou les deux allumés pour une comparaison A + B (le choix du mode de comparaison n'apparaît qu'avec les deux) ;
  - les boutons « Début ici » et « Fin ici » deviennent [ et ] ;
  - la taille se choisit dans un menu (Originale, Moitié, Personnalisée), le champ de résolution n'apparaît qu'en Personnalisée ;
  - le nom du fichier de sortie suit la source choisie tant qu'on ne l'a pas modifié à la main.

## [0.4.4]

- **L'interface ne se fige plus pendant les accès au serveur** : le scan du projet, l'ouverture d'une version (liste des images, en-tête EXR, ffprobe) et le panneau Métadonnées se font en arrière-plan. Pendant la lecture, les métadonnées ne sont plus relues. Seule la reprise de la session au démarrage reste faite d'un bloc.
- **Films** : un seul appel à ffprobe par film au lieu de deux (154 → 72 ms), et la conversion YUV → RGB se fait sur la carte graphique au lieu du processeur (18 ms par image 4K libérées). Si la carte ne le permet pas, CheckMate reprend l'ancien calcul.
- **EXR sans alpha** gardés en RGB dans le cache : 25 % de mémoire en moins et chargement plus rapide (48 images 4K : 3,1 s / 3,0 Go → 1,2 s / 2,3 Go).

## [0.4.3]

- **Chargement des EXR 2 fois plus rapide** : 48 images 4K mises en cache en 1,6 s au lieu de 3,2 à 3,5 s (4 cœurs). La remise en ordre des pixels et le test de l'alpha ont été réécrits (résultat identique au bit près).
- **Pipette instantanée** sur les EXR en demi-flottant et les images 8 bits : les valeurs sont lues dans le cache, sans relire le fichier sur le serveur. Pour les EXR 32 bits, une seule relecture à la fois, et au plus 2 images gardées (au lieu de 4 de 133 Mo en 4K, plus une relecture par image pendant la lecture).
- **Mémoire mieux tenue** : la mémoire de travail des lecteurs du cache (fichier lu, plans décodés) est limitée au quart du budget du cache. Avant, elle s'ajoutait sans limite (jusqu'à 2,5 Go sur un poste 16 cœurs en 4K).

## [0.4.2]

- **QuickTime longs** : un film plus gros que le cache n'est plus redécodé depuis le début en boucle. Seules les images autour de la tête de lecture sont décodées, ffmpeg se place directement au bon endroit (20 s de lecture d'un film 1080p trop gros : 600 images décodées au lieu de 4 325).
- **Fichiers abîmés** : une image ou une vidéo aux dimensions aberrantes (plus de 32 768 px de côté ou de 16K × 8K de surface) est refusée avec un message, au lieu de faire planter CheckMate.
- **Profil pipeline** : la profondeur de sous-dossiers lue dans une version est maintenant bien appliquée (avant, le scan lisait toujours 2 niveaux).
- **TIFF 8 bits** : décodage direct, environ 4 fois plus rapide.
- Le dossier `source` contient maintenant aussi `assets` (table couleur, icônes) : la source se compile seule.

## [0.4.1]

- **Fenêtre d'export redimensionnable** (coin en bas à droite) : l'aperçu et la mini-timeline grandissent avec elle.
- **Cadence de l'export** : même saisie que le lecteur, un champ libre + le menu déroulant 23.976 / 24 / 25 / 30 / 50 / 60 (23.976 est écrit exactement 24000/1001 dans le fichier).
- Fin d'export : le bouton « Ouvrir le dossier » n'est plus coupé (le nom du fichier exporté s'affiche à côté, le chemin complet en survol).
- **Effacer in / out** : petit bouton ✕ juste à droite de « in … · out … » dans la barre du bas (visible quand un in ou un out est posé). Raccourci : Alt+X.

## [0.4.0]

- **Nouvelle section de boutons** sous TC (après une ligne de séparation) : Copier et Exporter.
- **Copier** : met dans le presse-papiers l'image affichée, telle qu'à l'écran : mode de comparaison (A, B, split, côte à côte, différence, superposition), annotations (si elles sont affichées) et cartouche du n° de frame (ex. 33 et 34 / 89, ou le timecode si TC est actif). On colle ensuite directement dans un mail, Teams, Slack, Photoshop…
- **Exporter** : ouvre la fenêtre d'export vidéo, avec un aperçu de la frame choisie.
  - Source : A, B, ou A + B avec le mode de comparaison voulu (split, côte à côte, différence, superposition), avec les réglages du lecteur.
  - Taille : originale, moitié ou personnalisée (proportions bloquées ou non).
  - Cadence : celle du lecteur par défaut, modifiable.
  - Format : MP4 H.264 (qualité CRF, préréglage de vitesse, 4:2:0 ou 4:4:4), ProRes 422 HQ ou ProRes 4444. Couleurs en Rec.709.
  - Plage : tout le shot, ou couper le début et la fin en glissant les poignées jaunes de la mini-timeline (boutons « Début ici », « Fin ici », « In / Out du lecteur »).
  - Incrustations : annotations, n° de frame / timecode.
  - Son : oui / non, avec le codec (MP4 : AAC ou MP3 et le débit ; MOV : PCM 24 bits, PCM 16 bits ou AAC). Le son est pris du film source, recalé sur la plage choisie.
  - L'export tourne en tâche de fond avec une barre de progression et un bouton Annuler ; à la fin, « Ouvrir le dossier ».
- ffmpeg fourni remplacé par une version qui contient l'encodeur H.264 (x264) ; sa licence (GPL) est dans le dossier ffmpeg.

## [0.3.13]

- **Menu du filtre** : « Tout sélectionner » devient « Tout » ; lignes de séparation sous le titre et avant les boutons Tout / Aucun.
- **Département « flame »** ajouté au profil MTC, décoché par défaut dans le filtre (on peut le cocher ; le choix est ensuite gardé).
- **Profil MTC modifiable** dans Réglages > Pipeline (seul son nom reste fixe). Bouton « Restaurer la configuration par défaut » pour revenir au profil d'origine en cas de mauvaise manipulation (puis Appliquer).
- **Réglages plus lisibles** : chaque libellé est calé en haut de son réglage, sur sa première ligne, et les réglages sont plus espacés.

## [0.3.12]

- **Bouton filtre** : même hauteur que le bouton A (le champ de filtre aussi), avec le petit triangle qui signale le clic droit. Le menu des départements reste ouvert pendant qu'on coche / décoche ; il se ferme en cliquant à côté.
- **Glisser une version vers l'Explorateur** : glisser une version du navigateur hors de la fenêtre puis la déposer dans un dossier de l'Explorateur copie le média.
  - Si la version contient plusieurs médias (séquence EXR, JPG, MOV, MP4…), une petite liste apparaît à côté de la ligne pendant le glisser : survoler le média voulu, puis sortir de la fenêtre.
  - Une séquence d'images est copiée dans un dossier au nom de la version (suffixe _exr, _jpg… si la version a plusieurs séquences), avec toutes ses images. Un film est copié tel quel.
  - La copie se fait par l'Explorateur, avec sa fenêtre de progression.

## [0.3.11]

- **Timecode** : clic droit sur « TC » pour choisir « Timecode du média (métadonnées) » ou « Depuis 00:00:00:00 (début du shot) ». Le choix est mémorisé.
- **Copier A dans B** : glisser le bouton vert A sur le bouton B. B reçoit la même version, la même séquence, l'AOV, l'Entrée, la View et le pixel ratio de A (passe en mode volet si on était en A seule).
- **Rectangle / ellipse** : un seul bouton dans la barre de droite, rectangle par défaut. Maintenir le clic (ou clic droit) ouvre le choix ; le petit triangle en haut à droite signale ce menu. R et E au clavier marchent toujours.
- **Bouton i** : maintenir le clic (ou clic droit) pour choisir « Infos générales » ou « Métadonnées ». Les métadonnées s'affichent dans une fenêtre du même style : tous les attributs EXR de l'image affichée (toutes les parties), ou tout ce que ffprobe donne pour un QuickTime (conteneur, pistes, tags).

## [0.3.10]

- **Réglages** : les textes d'explication sont plus lumineux, donc lisibles.
- **Touche H en trois temps** : 1er appui, les infos des plates (en haut à droite) sont cachées mais le n° de frame reste ; 2e appui, tout est caché ; 3e appui, tout réapparaît.
- **Barre d'outils de droite** : lignes de séparation entre les outils d'annotation, le bloc annuler / effacer / frames annotées, et les outils du bas.
- **Bouton « TC »** (en bas de la barre) : remplace le grand n° de frame en haut à gauche par un timecode HH:MM:SS:FF. C'est celui du média s'il en a un (attribut timeCode des EXR, timecode des QuickTime), sinon il part de 00:00:00:00 à la première frame du shot. Le petit compteur (ex. 25 / 43) ne change pas. Le choix est mémorisé.

## [0.3.9]

- **AOV « ContactSheet »** : pour les EXR, le premier choix du menu AOV affiche une mosaïque de tous les calques de l'image (comme le LayerContactSheet de Nuke), avec le nom de chaque AOV en haut à gauche de sa vignette. La mosaïque garde la taille de l'image ; les calques sont rangés de gauche à droite puis de haut en bas, dans l'ordre du menu. Les AOV de données (profondeur, normales…) y sont montrés tels quels, avec la conversion de couleur du calque principal.

## [0.3.8]

- **Image fixe face à une vidéo** : quand un slot contient une seule image (un PNG, un JPG…) et l'autre une vidéo ou une séquence, l'image fixe est affichée sur toutes les frames (avant : seulement à la première, sinon « HORS PLAGE »). Si l'image fixe est en A, la timeline prend la durée de B.
- **« Attendre le cache »** passe dans Réglages > Général > Lecture, coché par défaut, avec une explication : coché, toutes les frames sont vues (la lecture attend celles qui ne sont pas encore chargées) ; décoché, la lecture reste en temps réel et saute les frames pas encore chargées. Le choix est mémorisé.
- **Bouton son** : icône haut-parleur ; un clic coupe le son et l'icône passe en haut-parleur barré.

## [0.3.7]

- **Son** : les QuickTime qui ont une piste son sont lus avec le son (sortie son par défaut de Windows). Dans la barre du bas : bouton « ♪ Son » pour couper / remettre, choix de la piste A ou B quand les deux en ont, volume. Le son est calé sur l'image ; il se coupe en pause, en attente du cache, en lecture arrière (ping-pong) et quand la cadence choisie n'est pas celle du film.
- **Mode de lecture** : la coche « Boucle » devient un menu Pas de boucle / Boucle (défaut) / Ping-pong (aller-retour). Le choix est mémorisé.
- **Bouton Info** (sous la pipette, barre de droite) : fenêtre noire transparente collée au bouton avec, pour A et B : nom, dossier, résolution (et pixel ratio), codec, format pixel, cadence, nombre de frames, durée en secondes, débit, taille, piste son (codec, fréquence, canaux, débit, durée).
- **Barre des slots** : les menus Entrée et View affichent leur texte en entier tant que A et B tiennent sur une ligne ; ils ne se raccourcissent que ce qu'il faut pour éviter que B passe à la ligne.
- **Clic droit dans le navigateur** : « Ouvrir le dossier » ouvre l'Explorateur Windows (avec le fichier sélectionné pour un média isolé) au lieu d'ouvrir le média ; « Copier le chemin » copie le chemin du dossier, sans le nom du fichier.

## [0.3.6]

- **QuickTime : 2 à 2,7 fois moins de mémoire.** Les frames vidéo sont gardées dans le cache telles qu'elles sortent du fichier (YUV 8 bits, avec le sous-échantillonnage de chrominance d'origine : 4:2:0 pour le H.264, 4:2:2 pour le ProRes 422) au lieu d'être converties en RGBA. La conversion en RGB se fait au moment de l'affichage (environ 4 ms par image HD). En 1920×1080 : 8,3 Mo par frame avant, 4,1 Mo en ProRes 422, 3,1 Mo en H.264. Les vidéos avec alpha (ProRes 4444 avec alpha…) restent en RGBA.
- **Jamais plus profond que la source** : vidéo → 8 bits ; JPG, PNG 8 bits et maintenant TIFF 8 bits → 8 bits (les TIFF 8 bits étaient chargés en demi-flottant, 2 fois trop) ; EXR half → half ; PNG / TIFF 16 bits et EXR 32 bits float → half (16 bits). L'option « cache 8 bits » des réglages peut descendre encore l'EXR en 8 bits.

## [0.3.5]

- **Glisser-déposer** dans la fenêtre : un média (image d'une séquence, QuickTime) ou un dossier d'images s'ouvre en A ; en déposant deux éléments à la fois, le second s'ouvre en B (côte à côte) ; un dossier projet (sans images directement dedans) devient la racine du navigateur projet. Un cadre bleu indique ce qui va se passer pendant le survol.
- **Pipette (P)** : une loupe circulaire suit le pointeur (17 pixels du fichier grossis, pixel visé encadré) et les valeurs s'affichent sous le cercle : coordonnées, valeur source, valeur affichée. Elle fonctionne sur les deux moitiés en côte à côte et en split ; en superposition et en différence, les valeurs de A et de B sont données ensemble.
- Le panneau « Navigateur » s'appelle « Navigateur projet » (menu Affichage).

## [0.3.4]

- La **disposition est gardée** d'un lancement à l'autre : taille et position de la fenêtre (ou plein écran), panneaux Navigateur / Notes affichés ou masqués et leur largeur, outils d'annotation, infos à l'écran, shots dépliés et départements repliés dans le navigateur. Elle est enregistrée en continu, donc conservée même si le logiciel est fermé brutalement.

## [0.3.3]

- Barres A / B plus compactes : les menus **View** et **Entrée** sont plus étroits (texte tronqué, nom complet au survol de la liste), pour que A et B tiennent sur une ligne.
- Le menu pixel ratio s'appelle **Pxl** (« pixel ratio » en tête de la liste) ; le HUD affiche « Pxl 2 ».

## [0.3.2]

- **Médias anamorphosés** : le pixel aspect ratio est lu dans les métadonnées (EXR `pixelAspectRatio`, QuickTime `sample_aspect_ratio`) et l'image est désanamorphosée à l'affichage. Le menu compact **PAR** de chaque slot (A et B séparément) permet de le forcer : Auto, 1, 1.25, 1.33, 1.5, 1.8, 2 ou une valeur libre. Une valeur forcée s'affiche en orange et reste mémorisée pour ce média. Le HUD indique « PAR 2 ». Les comparaisons, la pipette (coordonnées du fichier), les annotations et l'export suivent le même espace. Si B n'a pas les mêmes proportions que A, il est centré sans être déformé.
- **Valider une version orange** : clic droit > « ✓ Valider (ignorer l'avertissement) » la fait passer en vert (plage différente de la version précédente, frames manquantes…). « Annuler la validation » la remet en orange. Le choix est gardé après la fermeture du logiciel.
- **Superposition d'un masque AOV** : quand A est en RGBA et B sur une AOV (masque embarqué), le matte est pris automatiquement dans B et posé sur A. Les boutons **A / B** à côté de « Matte : » permettent de choisir le slot qui porte le matte.

## [0.3.1]

- Le choix de l'**Écran** (type de moniteur) est passé dans **Réglages > Général** : il ne prend plus de place dans la barre A/B.
- Le profil pipeline par défaut s'appelle désormais **MTC**.
- La fenêtre **Réglages** est flottante : déplaçable, redimensionnable, taille fixe à l'ouverture, elle ne change plus de taille quand on change d'onglet. Ctrl+, ouvre l'onglet Général.
- Nouveau réglage **Langue** (Français par défaut, English) : toute l'interface est traduite immédiatement.

## [0.3.0]

- **Réglages** (Fichier > Réglages…, Ctrl+,) avec deux onglets : Cache et Pipeline.
- **Cache 8 bits** (Réglages > Cache, ou menu Cache) : les EXR sont gardés déjà convertis pour l'écran, environ deux fois moins de mémoire par image. En contrepartie, changer d'Entrée / View / Écran recharge les images et le chargement demande plus de calcul. Le mode flottant reste le défaut.
- **Pipeline** (Réglages > Pipeline) : l'arborescence, les départements et la nomenclature des versions sont décrits par un *profil*, modifiable sans toucher au programme (voir « Profils pipeline » plus bas). Le profil intégré « CheckMate (défaut) » reproduit le fonctionnement actuel.

## [0.2.4]

- Infos à l'écran : les lignes A / B n'affichent plus les espaces couleur (résolution et nom seulement).
- Menus de version A et B : seuls les départements cochés dans le filtre du navigateur sont listés (le département de A reste toujours listé).
- Au repos, l'interface ne se redessine plus en continu (processeur et carte graphique libérés).

## [0.2.3]

- En-tête : les cadres A, B et Écran ont exactement la même hauteur et sont alignés ; les boutons A / B ont la même hauteur que les cadres.

## [0.2.2]

- Les boutons de comparaison sont alignés sur le bord gauche du viewer.
- En-tête : cadre vert autour du bloc A, bleu autour du bloc B, gris autour de l'écran (comme les boutons A / B). Si la fenêtre est trop étroite, les blocs passent à la ligne au lieu d'être coupés.

## [0.2.1]

- TIFF : lecture des séquences 32 bits flottantes (et 16 bits, gris, RGBA, CMYK, plans séparés). Les TIFF flottants sont lus en ACEScg par défaut, comme les EXR.
- Le filtre de départements masque aussi « ia ».
- En cas de plantage : un message s'affiche et le détail est écrit dans `%APPDATA%\CheckMate\crash.log` ; le journal `%APPDATA%\CheckMate\checkmate.log` garde les erreurs (images illisibles, carte graphique…). Envoyez-les si un problème revient.

## [0.2.0]

Réécriture complète en **Rust** : un seul programme `CheckMate.exe`, sans Python ni installation.

- **Affichage sur la carte graphique** : la conversion couleur (OCIO / ACES 2.0), le split, la différence, la superposition roto, le côte à côte et le zoom sont calculés par le GPU. Changer d'Entrée / View / Écran ne recharge plus le cache.
- **Cache en demi-flottant** : les images sont gardées telles que lues (EXR en 16 bits flottants), la couleur est appliquée à l'affichage.
- **Lecture des EXR plus rapide** (un lecteur par cœur du processeur, priorité basse pour garder l'interface fluide).
- **Couleur** : la config OCIO ACES studio (ACES 2.0) est précalculée et intégrée à l'exe (aucun fichier .ocio à installer). Le chargement d'une config OCIO externe n'existe plus dans cette version.
- Les **annotations, notes et statuts** de la 0.1 sont repris tels quels (même dossier `%APPDATA%\CheckMate`).
- Si vous dézippez par-dessus la 0.1 (Python), les anciens fichiers (`.venv`, `checkmate\`, `run_checkmate.py`, `requirements.txt`, `build_exe.bat`) ne servent plus : vous pouvez les supprimer.
