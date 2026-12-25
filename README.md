# MSI Center voor Linux

[English](README.en.md)

Een kleine, snelle app voor MSI-laptops op Linux: prestaties, fans, batterij, sensoren en je koptelefoon in één rustig venster.

<p align="center"><img src="docs/screenshots/overzicht.png" width="420" alt="Het Overzicht met CPU, GPU, geheugen, fans en batterij"></p>

- **Licht:** start in ongeveer 0,2 seconde en gebruikt ongeveer 23 MB geheugen (26 MB als de NVIDIA-kaart wakker is).
- **Niets op de achtergrond:** sluit je het venster, dan is de app echt weg.
- **Zuinig:** meet alleen als het venster open en zichtbaar is, en maakt de NVIDIA-kaart nooit wakker.
- **Voorzichtig:** alle laptopinstellingen gaan via de `msi-ec`-driver en de kernel. De app schrijft nooit zelf naar de EC-chip.

> Dit is een hobbyproject. Het is niet gemaakt of goedgekeurd door MSI of Razer. Gebruik is op eigen risico.

## Werkt het op mijn laptop?

| | |
|---|---|
| **Getest op** | Alleen een MSI Stealth 15 A13VF met CachyOS, KDE Plasma en Wayland |
| **Andere MSI-laptops** | Zou moeten werken als [msi-ec](https://github.com/BeardOverflow/msi-ec) je model ondersteunt, met Intel of AMD. Niet getest. Wat je laptop niet kan, verbergt de app |
| **Vaste pc's** | Alleen Overzicht en Audio, want msi-ec is voor laptops gemaakt. Niet getest |
| **Andere Linux-versies** | Niet getest. Het pakket is voor Arch, CachyOS en andere systemen op basis van Arch |
| **Auto Tune** | Alleen getest op één laptop met een RTX 40-serie (RTX 4060) en een Intel i7-13620H. Werkt alleen op laptops met Intel en NVIDIA; anders verbergt de app de tab. Zie [De Auto Tune-tab](#de-auto-tune-tab) |
| **Koptelefoon** | Getest met de Razer Barracuda X Chroma met de USB-dongle (`1532:0574`). Heb je een andere? Zie [Andere koptelefoons](#andere-koptelefoons) |
| **Taal** | Nederlands en Engels. De app volgt je systeem, en je kunt het wijzigen bij Instellingen |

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
- **Batterij kalibreren:** voor als het percentage niet meer klopt. De app laadt de batterij vol, laat hem leeglopen tot 7 % en laadt hem weer vol. Linux kan niet ontladen met de lader erin, dus je krijgt een melding wanneer de lader eruit of erin moet. Daarna staat je eigen laadlimiet vanzelf terug. Sluit je de app tussendoor, dan gaat het verder zodra je hem weer opent. Eens in de paar maanden is genoeg. Deze functie is getest met een nagemaakte batterij, nog niet met een volledige ronde op een echte.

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
- **Accentkleur** en **taal** van de app.
- **Starten met het systeem:** opent het venster na het inloggen.
- **Instellingen terugzetten bij opstarten:** zet je laatste keuzes terug na een herstart.

## De Auto Tune-tab

> **Alleen getest op een RTX 40-serie**, en precies gezegd op één laptop: een MSI Stealth 15 A13VF met een RTX 4060 en een Intel i7-13620H. Daar is de volledige run geslaagd, met 35 minuten eindtest zonder fouten: de videokaart werd 3 % sneller met 15 % minder verbruik, de processor 7 % langzamer met 21 % minder verbruik. Op andere laptops kan het anders uitpakken. Gebruik is op eigen risico.
>
> Auto Tune is nieuw en zit nog niet in het pakket van versie 0.3. Wil je het nu al proberen, kies dan [Zelf bouwen](#zelf-bouwen).

<img src="docs/screenshots/auto-tune.png" width="360" alt="De tab Auto Tune">

Auto Tune zoekt zelf instellingen waarmee je processor en NVIDIA-kaart meer doen per watt. Eén klik op **Auto Tune starten**, en na ongeveer 50 minuten zie je het verschil in een tabel.

| Stap | Wat er gebeurt |
|---|---|
| Meten | Snelheid, verbruik en temperatuur op fabrieksinstellingen |
| Processor | Verlaagt het vermogen stap voor stap. Onder volle last mag dat hoogstens 8 % snelheid kosten |
| Videokaart, kern | Verhoogt de klokoffset per 30 MHz tot er een fout komt (hoogstens +240) en gaat dan 45 MHz onder de laatste goede waarde zitten |
| Videokaart, klok | Zoekt de zuinigste maximale klok die minstens zo snel is als af fabriek |
| Videogeheugen | Alleen als je dat aanzet |
| Eindtest | 35 minuten rekenen met foutcontrole: eerst samen, dan apart |

**Veiligheid**
- Nooit meer spanning en nooit een hogere vermogenslimiet dan af fabriek. Vergrendelingen in de BIOS blijven zoals ze zijn.
- Stopt meteen bij 97 °C (processor) of 86 °C (videokaart), een rekenfout, een driverfout of als de lader eruit gaat.
- Tijdens het zoeken is alles tijdelijk. Loopt de laptop vast, dan is na een herstart alles weer zoals het was, en blijft Auto Tune de volgende keer onder die waarde.
- Is de laptop niet netjes afgesloten terwijl de instellingen aan stonden, dan start hij op fabrieksinstellingen. Dat gebeurt ook als je hem met de aan/uit-knop uitzet.
- **Alles terugzetten naar fabriek** kan altijd, met één knop.

**Goed om te weten**
- De videokaart wordt getest met rekenwerk, niet met echte 3D-beelden. Zie je beeldfouten of crasht een game, zet dan terug naar fabriek.
- Wordt je processor af fabriek al warmer dan 97 °C onder volle last, dan stopt Auto Tune al bij de eerste meting.
- Nodig: `stress-ng` en NVIDIA-driver 555 of nieuwer.

In de terminal (bij het pakket staat het in `/usr/lib/msi-center`):
```bash
/usr/local/lib/msi-center/msi-autotune status
```
Met `sudo` kun je ook `detect` (wat kan mijn laptop?), `tune --proef` (korte proefrit die niets bewaart) en `reset` gebruiken. Het logboek staat in `/var/log/msi-autotune.log`.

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

## Andere koptelefoons

- **Equalizer en volume** werken met elke koptelefoon: kies de jouwe op de Audio-tab en klik op **Stel in**.
- **Batterij, sidetone, automatisch uitschakelen, verlichting aan/uit en meer** gaan via [HeadsetControl](https://github.com/Sapd/HeadsetControl). Dat kent veel modellen van onder andere Logitech, SteelSeries, HyperX en Corsair. [Kijk of de jouwe erbij staat](https://github.com/Sapd/HeadsetControl#supported-devices). De app toont alleen wat HeadsetControl voor jouw koptelefoon opgeeft.

Ik heb deze koptelefoons zelf niet en kon dit deel alleen met voorbeeldgegevens testen. Laat het [hier](https://github.com/kefke99/msi-center-linux/issues) weten als de jouwe werkt, of juist niet.

## Installeren

Voor Arch en CachyOS.

1. **MSI-laptop? Installeer de driver** uit de AUR. Je hebt ook de headers van je kernel nodig (bijvoorbeeld `linux-cachyos-headers`). Op een vaste pc sla je deze stap over.
   ```bash
   paru -S msi-ec-dkms-git
   ```
2. **Download de app:**
   ```bash
   curl -LO https://github.com/kefke99/msi-center-linux/releases/latest/download/msi-center-linux-x86_64.pkg.tar.zst
   ```
3. **Installeer hem:**
   ```bash
   sudo pacman -U msi-center-linux-x86_64.pkg.tar.zst
   ```
4. **Herstart je computer één keer.** Daarna staat **MSI Center** in het startmenu.

Het pakket regelt ook de rechten voor je account en de opstart-service. Wat er precies op je systeem komt, staat [hieronder](#wat-wordt-er-op-je-systeem-gezet). Updaten doe je door stap 2 en 3 te herhalen.

## Verwijderen

```bash
sudo pacman -R msi-center-linux
```

De driver blijft staan. Je eigen instellingen blijven in `~/.config/msi-center`; die map mag je weggooien.

## Zelf bouwen

Je hebt `rust` en `git` nodig.

```bash
git clone https://github.com/kefke99/msi-center-linux.git
```
```bash
cd msi-center-linux
```
```bash
./install.sh
```
```bash
sudo ./system/install-system.sh
```

Log daarna uit en weer in. Updaten: `git pull` en opnieuw `./install.sh`. Verwijderen: `./uninstall.sh`. Doe dat ook voordat je overstapt op het pakket, want ze kunnen niet allebei geïnstalleerd zijn.

## Wat wordt er op je systeem gezet?

**In je eigen map** (de eerste vier alleen als je zelf bouwt):
- `~/.local/bin/msi-center`: de app
- `~/.local/share/applications/msi-center.desktop`: het item in het startmenu
- `~/.local/share/applications/msi-center-cycle-shift.desktop` en een regel in `~/.config/kglobalshortcutsrc`: de sneltoets Meta+Alt+M
- `~/.local/share/icons/hicolor/scalable/apps/msi-center.svg`: het icoon
- `~/.config/msi-center/settings`: je accentkleur, verlichting, EQ, eigen presets en profielen
- `~/.config/msi-center/backup/`: de EQ die je vóór deze app had. `uninstall.sh` zet hem terug
- `~/.config/pipewire/filter-chain.conf.d/msi-center-headset-eq.conf`: de equalizer, alleen als je de equalizer gebruikt. PipeWire laadt hem via de standaardservice `filter-chain`
- `~/.config/autostart/msi-center.desktop`: alleen als je "Starten met het systeem" aanzet

**Systeem:**

Het pakket zet de bestanden hieronder in `/usr/lib` in plaats van `/etc` en `/usr/local/lib`, en de app in `/usr/bin`.
- Groep `msi`, met jouw account als lid
- `/etc/udev/rules.d/99-msi-center.rules`: geeft groep `msi` schrijfrecht op alleen de msi-ec-instellingen, de laadlimiet en de toetsenbordverlichting, plus leesrecht op het CPU-vermogen
- `/etc/udev/rules.d/70-msi-center-headset.rules`: laat jou (zonder root) praten met alleen deze koptelefoon
- `/usr/local/lib/msi-center/msi-center-apply`: het hulpscript voor die rechten en het terugzetten
- `/etc/systemd/system/msi-center-restore.service`: draait één keer bij het opstarten, zet je laatste keuzes terug en stopt
- `/var/lib/msi-center/state`: je laatste keuzes (shift mode, laadlimiet enz.)
- `/usr/local/lib/msi-center/msi-autotune` en `/usr/share/polkit-1/actions/org.msicenter.autotune.policy`: het hulpprogramma van Auto Tune (vraagt altijd je wachtwoord)
- `/etc/systemd/system/msi-autotune.service` en `msi-autotune-resume.service`: zetten geteste instellingen terug na het opstarten en na de slaapstand. Zonder Auto Tune doen ze niets
- `/var/lib/msi-autotune/` en `/var/log/msi-autotune.log`: de gevonden instellingen, het rapport en het logboek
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
- [HeadsetControl](https://github.com/Sapd/HeadsetControl), voor alle andere koptelefoons
- [OpenRazer #2704](https://github.com/openrazer/openrazer/issues/2704), [batterywatch](https://github.com/itayavra/batterywatch), [razer-headset-linux](https://github.com/Godera3/razer-headset-linux), [Periphera](https://github.com/AUSSIEbattler96-AI/Periphera) en OpenRGB, voor het uitzoeken van de Razer-koptelefoon
- Gebouwd met hulp van [Claude Code](https://claude.com/claude-code)

<a href="https://slint.dev"><img src="https://raw.githubusercontent.com/slint-ui/slint/master/logo/MadeWithSlint-logo-whitebg.png" width="140" alt="Made with Slint"></a>

## Licentie

[MIT](LICENSE). MSI, Razer en NVIDIA zijn merken van hun eigenaars.
