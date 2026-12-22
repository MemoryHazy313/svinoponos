SvinoPonos 2.1.5 — навигатор по сундукам, посылкам и загадкам для Silver Palace

Как запустить
1. Распакуйте архив целиком в папку, куда можно писать (не в Program Files). Не вынимайте один exe:
   рядом должны лежать onnxruntime.dll и папка models, без них не работают распознавание UID и автоотметка.
2. Запустите svinoponos.exe. При первом запуске программа спросит, проверять ли обновления на GitHub,
   и откроет мастер первого запуска: он поможет выбрать области экрана.
3. Нажмите «Старт», когда игра открыта. Ярлык на рабочий стол: правый щелчок по
   svinoponos.exe → «Отправить» → «Рабочий стол (создать ярлык)».

Что программа делает и чего не делает
- Читает только выбранные области экрана, кадры не сохраняет на диск.
- Не читает память игры, ничего в неё не внедряет и не нажимает за вас.
- В интернет ходит только для проверки обновлений на github.com/gtkdmg/svinoponos и только с вашего
  согласия. Точки и карту берёт из кэша ваших браузеров, после того как вы сами открыли сайты.
- Настройки, прогресс, база точек и карта лежат в папке data рядом с svinoponos.exe. База и карта
  вшиты в программу и распаковываются туда при первом запуске; данные прежних версий из
  %LOCALAPPDATA%\SvinoPonos программа предложит перенести.

Требования: Windows 10 (2004) или 11, 64-бит.

----------------------------------------------------------------------------------
SvinoPonos 2.1.5 — chest, parcel and puzzle navigator for Silver Palace

1. Extract the whole archive to a folder you can write to (not Program Files); keep onnxruntime.dll
   and the models folder next to svinoponos.exe: they are needed for UID reading and auto-marking.
2. Run svinoponos.exe. On first run it asks whether to check GitHub for updates, then the first-run
   wizard helps pick the screen areas.
3. Press Start while the game is open.

Reads only the selected screen areas (frames stay in memory), never reads game memory, injects or
sends input. It goes online only to check github.com/gtkdmg/svinoponos for updates, and only if you
allow it; markers and the map come from your browsers' cache after you open the sites yourself.
Settings, progress, the markers database and the map live in the data folder next to svinoponos.exe;
data from older versions in %LOCALAPPDATA%\SvinoPonos can be moved there on first run.

Licence: MIT (LICENSE.txt). Third-party components: THIRD-PARTY-NOTICES.txt.
