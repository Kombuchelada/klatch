#pragma once

// Not KDE's names without `.h`: cxx-qt-build only passes on files that have it.
#include <kcolorschememanager.h>
#include <kicontheme.h>
#include <QModelIndex>

// KDE's own way for an app to have other colors than the desktop. It remembers them in klatchrc.
// Qt's (QStyleHints::setColorScheme) does nothing on Plasma up to at least 6.6.

/// Gives icons the color of the text on desktops other than Plasma, where dark ones would otherwise be
/// invisible in dark colors. Only works before there is an application.
inline void colorIcons()
{
    KIconTheme::initTheme();
}

/// The id of the chosen color scheme, or nothing while the app has the desktop's colors. The first
/// call puts the remembered one into effect.
inline QString chosenColors()
{
    return KColorSchemeManager::instance()->activeSchemeId();
}

inline void chooseColors(const QString &scheme)
{
    auto *manager = KColorSchemeManager::instance();
    manager->activateScheme(manager->indexForSchemeId(scheme));
}
