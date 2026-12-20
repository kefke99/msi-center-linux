# MSI Center voor Linux

[English](README.en.md)

Een kleine, snelle app voor MSI-laptops op Linux: prestaties, fans, batterij, sensoren en een Razer-koptelefoon in één rustig venster.

<p align="center"><img src="docs/screenshots/overzicht.png" width="420" alt="Het Overzicht met CPU, GPU, geheugen, fans en batterij"></p>

- **Licht:** start in ongeveer 0,2 seconde en gebruikt ongeveer 22 MB geheugen (26 MB als de NVIDIA-kaart wakker is).
- **Niets op de achtergrond:** sluit je het venster, dan is de app echt weg.
- **Zuinig:** meet alleen als het venster open en zichtbaar is, en maakt de NVIDIA-kaart nooit wakker.
- **Voorzichtig:** alle laptopinstellingen gaan via de `msi-ec`-driver en de kernel. De app schrijft nooit zelf naar de EC-chip.

> Dit is een hobbyproject. Het is niet gemaakt of goedgekeurd door MSI of Razer. Gebruik is op eigen risico.

## Werkt het op mijn laptop?

| | |
|---|---|
| **Getest op** | Alleen een MSI Stealth 15 A13VF met CachyOS, KDE Plasma en Wayland |
| **Andere MSI-laptops** | Kan werken als [msi-ec](https://github.com/BeardOverflow/msi-ec) je model ondersteunt, maar is niet getest. Wat je laptop niet kan, verbergt de app |
| **Andere Linux-versies** | Niet getest. De uitleg hieronder is voor Arch en CachyOS |
| **Koptelefoon** | Alleen de Razer Barracuda X Chroma met de USB-dongle (`1532:0574`). Zonder koptelefoon werkt de rest gewoon |
| **Taal** | De app zelf is in het Nederlands |

## De tabs

Ga in de app met je muis over een **?** voor een korte uitleg onderaan het venster.

### Overzicht
De foto hierboven. Je ziet de CPU (gebruik per kern, kloksnelheid, temperatuur, vermogen), GPU, geheugen, fans, batterij, schijven en netwerk, met grafiekjes van de laatste minuut. Slaapt de NVIDIA-kaart, dan staat er "Slaapt".

### Prestaties
<img src="docs/screenshots/prestaties.png" width="360" alt="De tab Prestaties">

- **Shift mode:** Eco is zuinig en stil, Comfort is gebalanceerd, Turbo geeft alle kracht.
- **Fan mode:** Auto, Silent (stiller maar warmer) of Advanced (de curve die in de laptop zelf staat).
- **Cooler Boost:** alle fans op maximum. Dat is luid.
- **GPU-modus:** laat zien via welke videokaart je scherm loopt. Wisselen kan ook, zie [GPU-modus](#gpu-modus).

### Batterij
<img src="docs/screenshots/batterij.png" width="360" alt="De tab Batterij">

- **Gezondheid:** hoeveel er nog in je batterij past vergeleken met nieuw.
- **Laadlimiet:** stop met laden bij 60, 80 of 100 %, of kies zelf met het schuifje. Een lagere limiet is beter voor een laptop die vaak aan de lader hangt.
- **Super Battery:** langer op de batterij, met minder prestaties.

### Systeem
<img src="docs/screenshots/systeem.png" width="360" alt="De tab Systeem">

- **Webcam:** staat hij uit, dan ziet geen enkele app hem meer.
- **Fn- en Windows-toets wisselen.**
- **Toetsenbordverlichting:** helderheid in stappen.

### Audio
Voor de Razer Barracuda X Chroma. Bovenaan staan altijd de verbinding, de batterij en het volume.

| Equalizer | Verlichting | Overig |
|---|---|---|
| <img src="docs/screenshots/audio-equalizer.png" width="260" alt="Equalizer met 10 banden"> | <img src="docs/screenshots/audio-verlichting.png" width="260" alt="Kleuren en effecten"> | <img src="docs/screenshots/audio-overig.png" width="260" alt="Sidetone en automatisch uitschakelen"> |

Meer uitleg staat bij [De Audio-tab](#de-audio-tab-razer-barracuda-x-chroma).

### Instellingen
<img src="docs/screenshots/instellingen.png" width="360" alt="De tab Instellingen">

- **Profielen:** Gamen, Werk en Stil zetten met één klik meerdere dingen tegelijk goed. Je kunt er ook een equalizer en kleur voor je koptelefoon aan koppelen.
- **Accentkleur** van de app.
- **Starten met het systeem:** opent het venster na het inloggen.
- **Instellingen terugzetten bij opstarten:** zet je laatste keuzes terug na een herstart.

## De Audio-tab (Razer Barracuda X Chroma)

Werkt via de **USB-dongle** (2.4 GHz). Razer-software, OpenRazer of OpenRGB is niet nodig.

- **Equalizer:** 10 banden van 31 Hz tot 16 kHz (±12 dB), zes vaste presets en je eigen presets. Hij werkt alleen op de koptelefoon, nooit op je speakers, en blijft werken als de app dicht is.
- **Verlichting:** vaste kleur, ademen, spectrum, golf of uit, met helderheid.
- **Sidetone:** hoor je eigen stem, met 16 niveaus. De koptelefoon onthoudt dit zelf.
- **Automatisch uitschakelen:** na 15 of 30 minuten, of nooit. Ook dit onthoudt de koptelefoon zelf.
- **Batterij:** percentage, opladen ja/nee en een melding bij 15 %.
- **Profielen:** zet je EQ en verlichting goed en klik bij Instellingen op "Bewaar huidige".

**Wat niet kan, en waarom**

| Wat | Waarom niet |
|---|---|
| Ademen, spectrum en golf als de app dicht is | De koptelefoon kent deze effecten zelf niet. De app stuurt elke kleur apart. Na het sluiten zie je de vaste kleur. |
| Verlichting terugzetten en batterijmelding als de app dicht is | Daarvoor zou er altijd iets op de achtergrond moeten draaien. |
| Instellen via Bluetooth | De bekende commando's werken alleen via de dongle. |
| Zien of de koptelefoon uit staat of op Bluetooth zit | De dongle meldt in beide gevallen hetzelfde. |
| THX / 7.1-geluid | Dat is Windows-software van Razer. |

De EQ-presets van Razer zelf (Game, Music, Movie) zet de app uit, zodat je geen twee equalizers over elkaar hoort.
De stand bekijken in de terminal kan ook: `msi-center --headset`.

## Installeren

De uitleg is voor Arch en CachyOS.

1. Installeer Rust en git:
   ```bash
   sudo pacman -S --needed rust git
   ```
2. Installeer de driver uit de AUR. Je hebt daarvoor ook de headers van je kernel nodig (bijvoorbeeld `linux-cachyos-headers`). Herstart daarna.
   ```bash
   paru -S msi-ec-dkms-git
   ```
3. Haal de code op:
   ```bash
   git clone https://github.com/GEBRUIKERSNAAM/msi-center-linux.git
   ```
   ```bash
   cd msi-center-linux
   ```
4. Bouw en installeer de app (zonder `sudo`). Heb je de koptelefoon, steek dan eerst de dongle erin: alleen dan wordt de equalizer klaargezet.
   ```bash
   ./install.sh
   ```
5. Installeer het systeemdeel. Dit geeft de app rechten en zet de opstart-service klaar:
   ```bash
   sudo ./system/install-system.sh
   ```
6. **Log uit en weer in.** Daarna staat **MSI Center** in het startmenu.

Wat er precies op je systeem komt, staat [hieronder](#wat-wordt-er-op-je-systeem-gezet).

## Updaten

Haal de nieuwe code op met `git pull` en start opnieuw `./install.sh`. Het script zegt het als je ook het systeemdeel opnieuw moet installeren.

## Verwijderen

```bash
./uninstall.sh
```

Dit haalt alles weg wat in de lijst hieronder staat en vraagt om je wachtwoord voor het systeemdeel.
De driver en Rust blijven staan. Gebruik je ze nergens anders voor en wil je ze ook weg:
```bash
sudo pacman -R msi-ec-dkms-git rust
```

## Wat wordt er op je systeem gezet?

**In je eigen map (zonder sudo):**
- `~/.local/bin/msi-center`: de app
- `~/.local/share/applications/msi-center.desktop`: het item in het startmenu
- `~/.local/share/applications/msi-center-cycle-shift.desktop` en een regel in `~/.config/kglobalshortcutsrc`: de sneltoets Meta+Alt+M
- `~/.local/share/icons/hicolor/scalable/apps/msi-center.svg`: het icoon
- `~/.config/msi-center/settings`: je accentkleur, verlichting, EQ, eigen presets en profielen
- `~/.config/msi-center/backup/`: de EQ die je vóór deze app had. `uninstall.sh` zet hem terug
- `~/.config/pipewire/filter-chain.conf.d/msi-center-headset-eq.conf`: de equalizer, alleen als je de koptelefoon hebt. PipeWire laadt hem via de standaardservice `filter-chain`
- `~/.config/autostart/msi-center.desktop`: alleen als je "Starten met het systeem" aanzet

**Systeem (via `sudo ./system/install-system.sh`):**
- Groep `msi`, met jouw account als lid
- `/etc/udev/rules.d/99-msi-center.rules`: geeft groep `msi` schrijfrecht op alleen de msi-ec-instellingen, de laadlimiet en de toetsenbordverlichting, plus leesrecht op het CPU-vermogen
- `/etc/udev/rules.d/70-msi-center-headset.rules`: laat jou (zonder root) praten met alleen deze koptelefoon
- `/usr/local/lib/msi-center/msi-center-apply`: het hulpscript voor die rechten en het terugzetten
- `/etc/systemd/system/msi-center-restore.service`: draait één keer bij het opstarten, zet je laatste keuzes terug en stopt
- `/var/lib/msi-center/state`: je laatste keuzes (shift mode, laadlimiet enz.)
- `/usr/local/lib/msi-center/msi-center-gpumode` en `/usr/share/polkit-1/actions/org.msicenter.gpumode.policy`: alleen voor het wisselen van de GPU-modus (vraagt altijd je wachtwoord)

## GPU-modus

- **Hybride** (standaard): het scherm loopt via Intel en de NVIDIA-kaart springt bij als een game hem nodig heeft. Daarna gaat hij vanzelf weer slapen.
- **Alleen Intel**: de NVIDIA-kaart gaat helemaal uit. Dat is het zuinigst, maar je kunt dan niet gamen op de RTX.
- **Alleen NVIDIA** gaat via de MUX-switch. Op Linux kan dat alleen veilig in het BIOS, als die optie er is.

Om te kunnen wisselen heb je `envycontrol` nodig:
```bash
paru -S envycontrol
```
Na het wisselen moet je herstarten.

## Sneltoets

**Meta+Alt+M** wisselt naar de volgende shift mode (Eco → Comfort → Turbo) en toont een korte melding rechtsonder.
De Meta-toets is de Windows-toets.

Andere toets kiezen: Systeeminstellingen → Sneltoetsen → zoek "MSI Center".
Uit de terminal werkt het ook: `msi-center --cycle-shift` of `msi-center --shift turbo`.

## Voor nieuwsgierigen

- Rust + Slint, met een software-renderer: geen OpenGL, dus de NVIDIA-GPU wordt nooit gewekt.
- NVML (`libnvidia-ml`) wordt alleen geladen als de GPU al wakker is, en na elke meting weer losgelaten. Dat scheelt ruim 20 MB. Na een paar seconden 0 % gebruik laat de app hem 20 seconden met rust, zodat hij kan inslapen.
- Code: `src/` (Rust), `ui/app.slint` (interface), `system/` (rechten en opstart-service).
- Opstarttijd meten: `MSI_CENTER_BENCH=1 msi-center`
- Onderzoek: [de laptop](docs/fase-1-hardware.md) en [de koptelefoon](docs/koptelefoon.md).

## Met dank aan

- [msi-ec](https://github.com/BeardOverflow/msi-ec), de driver waar de laptopfuncties op draaien
- [OpenRazer #2704](https://github.com/openrazer/openrazer/issues/2704), [batterywatch](https://github.com/itayavra/batterywatch), [razer-headset-linux](https://github.com/Godera3/razer-headset-linux), [Periphera](https://github.com/AUSSIEbattler96-AI/Periphera) en OpenRGB, voor het uitzoeken van de koptelefoon
- Gebouwd met hulp van [Claude Code](https://claude.com/claude-code)

<a href="https://slint.dev"><img src="https://raw.githubusercontent.com/slint-ui/slint/master/logo/MadeWithSlint-logo-whitebg.png" width="140" alt="Made with Slint"></a>

## Licentie

[MIT](LICENSE). MSI, Razer en NVIDIA zijn merken van hun eigenaars.
