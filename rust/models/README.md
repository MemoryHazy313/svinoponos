# Модели распознавания

Сюда кладутся модели PaddleOCR PP-OCRv4 в формате ONNX (Apache License 2.0):

- `ch_PP-OCRv4_det_infer.onnx`
- `ch_PP-OCRv4_rec_infer.onnx`

В репозиторий они не входят: возьмите их из папки `models` архива релиза
(Releases → `SvinoPonos-2.0.2-windows-x64.zip`). Библиотеку `onnxruntime.dll` из того же архива положите в `rust\ort`.
