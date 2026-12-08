#!/usr/bin/env python3
"""Projet de démonstration pour les captures d'écran de la documentation.

Crée, selon le profil pipeline intégré (« CheckMate »), un petit projet aux images de synthèse (PNG 1280 × 720,
frames 1001-1024) :

    <racine>/WORK/shots/<shot>/images/<département>/<shot>-<département>-<branche>_v###/

- shots 0010, 0020, 0030 ; plate (labo/graded) dans les trois ;
- 0010 : animation v001, lighting v001 à v003, compositing v001 et v002, roto v001 ;
- compositing v002 a des frames manquantes (1013-1015) pour montrer les pastilles orange et la barre de
  temps en rouge ;
- la plate de 0010 contient la balle, pour que la roto s'y superpose.

Aucun média réel : tout est calculé ici (numpy + Pillow).

Usage :  python3 tools/demo_project.py /chemin/du/projet
Puis :   checkmate /chemin/du/projet
"""

import os
import sys

import numpy as np
from PIL import Image

W, H = 1280, 720
FRAMES = range(1001, 1025)
HORIZON = H * 0.62

yy, xx = np.mgrid[0:H, 0:W].astype(np.float32)
rng = np.random.default_rng(1)


def background(k, warm=1.0):
    """Ciel, montagnes et sol en damier (valeurs linéaires). `k` : numéro de frame depuis 1."""
    t = yy / H
    sky = np.stack([0.25 + 0.5 * t, 0.38 + 0.4 * t, 0.62 + 0.25 * t], -1)
    ground = yy > HORIZON
    g = (yy - HORIZON) / (H - HORIZON)
    gc = np.stack([0.32 - 0.12 * g, 0.30 - 0.13 * g, 0.26 - 0.12 * g], -1)
    # damier en perspective, qui défile avec la frame
    u = (xx - W / 2) / np.maximum(yy - HORIZON + 1, 1) * 60 + k * 0.6
    v = 4000 / np.maximum(yy - HORIZON + 1, 1)
    checker = ((np.floor(u / 40) + np.floor(v / 8)) % 2)[..., None]
    gc = gc * (0.85 + 0.15 * checker)
    img = np.where(ground[..., None], gc, sky)
    # montagnes
    ridge = HORIZON - 90 - 50 * np.sin(xx / 170 + 1) - 30 * np.sin(xx / 63)
    mountain = (yy > ridge) & ~ground
    shade = (0.8 + 0.2 * (yy - ridge) / 120)[..., None]
    img = np.where(mountain[..., None], np.array([0.22, 0.26, 0.34]) * shade, img)
    img[..., 0] *= warm
    img[..., 2] /= warm
    return img + rng.normal(0, 0.008, img.shape)


def ball(k, light=(-0.5, -0.6, 0.62), color=(0.9, 0.35, 0.15)):
    """Balle qui rebondit : couleur, couverture (alpha anticrénelé) et ombre au sol."""
    cx = 300 + k * 28
    cy = HORIZON - 120 - 60 * abs(np.sin(k / 7))
    r = 110
    dx, dy = (xx - cx) / r, (yy - cy) / r
    d2 = dx * dx + dy * dy
    nz = np.sqrt(np.clip(1 - d2, 0, 1))
    lv = np.array(light)
    lv = lv / np.linalg.norm(lv)
    lambert = np.clip(dx * lv[0] + dy * lv[1] + nz * lv[2], 0, 1)
    spec = lambert**40
    rgb = np.array(color)[None, None] * (0.12 + 0.88 * lambert[..., None]) + spec[..., None] * 0.8
    alpha = np.clip((1 - np.sqrt(d2)) * r, 0, 1)
    shadow = np.exp(-(((xx - cx - 40) / (r * 1.2)) ** 2 + ((yy - HORIZON - 40) / (r * 0.25)) ** 2))
    return rgb, alpha, shadow


def render(bg, k, light, color):
    """Balle composée sur le fond, avec son ombre."""
    rgb, alpha, shadow = ball(k, light, color)
    a = alpha[..., None]
    return bg * (1 - 0.45 * shadow[..., None]) * (1 - a) + rgb * a


def save(path, img):
    """Écrit un PNG sRGB 8 bits (gamma 2.2) à partir de valeurs linéaires."""
    os.makedirs(os.path.dirname(path), exist_ok=True)
    srgb = np.clip(img, 0, 1) ** (1 / 2.2)
    Image.fromarray((srgb * 255 + 0.5).astype(np.uint8)).save(path)


def frame_path(root, shot, dept, name, frame, group=None):
    parts = [root, "WORK", "shots", shot, "images", dept] + ([group] if group else []) + [name]
    return os.path.join(*parts, f"{name}.{frame}.png")


def main():
    if len(sys.argv) != 2:
        sys.exit(__doc__)
    root = sys.argv[1]
    # lighting v001 → v003 : la lumière tourne, puis la balle change de couleur
    lightings = [
        ((-0.5, -0.6, 0.62), (0.9, 0.35, 0.15)),
        ((0.6, -0.5, 0.6), (0.9, 0.35, 0.15)),
        ((0.6, -0.5, 0.6), (0.2, 0.5, 0.95)),
    ]
    glow = np.exp(-(((xx - W * 0.85) / 500) ** 2 + ((yy - H * 0.2) / 300) ** 2))[..., None]
    glow = glow * np.array([0.35, 0.25, 0.1])
    for shot, warm, offset in [("0010", 1.0, 0), ("0020", 1.15, 10), ("0030", 0.9, 10)]:
        for frame in FRAMES:
            k = frame - 1000 + offset
            bg = background(k, warm)
            plate = f"{shot}-labo-main_v001"
            if shot != "0010":
                save(frame_path(root, shot, "labo", plate, frame, "graded"), bg)
                continue
            lit = [render(bg, k, light, color) for light, color in lightings]
            # la plate contient la balle telle que tournée (éclairage d'origine)
            save(frame_path(root, shot, "labo", plate, frame, "graded"), lit[0])
            _, alpha, _ = ball(k)
            name = f"{shot}-roto-ball_v001"
            save(frame_path(root, shot, "roto", name, frame), np.repeat(alpha[..., None], 3, -1))
            for ver, img in enumerate(lit, 1):
                name = f"{shot}-lighting-main_v{ver:03d}"
                save(frame_path(root, shot, "lighting", name, frame), img)
            for ver, img in enumerate(lit[1:], 1):
                if ver == 2 and frame in (1013, 1014, 1015):
                    continue  # frames manquantes, volontairement
                comp = img * np.array([1.05, 1.0, 0.92]) * 1.1 + glow
                name = f"{shot}-compositing-main_v{ver:03d}"
                save(frame_path(root, shot, "compositing", name, frame), comp)
            name = f"{shot}-animation-blocking_v001"
            save(frame_path(root, shot, "animation", name, frame), lit[2] * 0.7 + 0.15)
    print(f"Projet de démonstration écrit dans {root}")


if __name__ == "__main__":
    main()
