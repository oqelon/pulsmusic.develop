package ru.pulse.mobile

import androidx.core.content.FileProvider

/** Свой класс поставщика файлов: у приложения Tauri уже есть androidx FileProvider со своими путями — второй
 *  с тем же классом конфликтует при сборке. Этот отдаёт установщику Android только скачанное обновление. */
class PulseFileProvider : FileProvider()
