#include "Workbench.h"
#include "Assistant.h"

#include <QCommandLineOption>
#include <QCommandLineParser>
#include <QGuiApplication>
#include <QIcon>
#include <QLibraryInfo>
#include <QLocale>
#include <QQmlApplicationEngine>
#include <QQuickStyle>
#include <QQuickWindow>
#include <QSGRendererInterface>
#include <QTranslator>
#include <QVariant>

#ifdef TRAMAVELO_ENABLE_SMOKE
bool startSmoke(Workbench &, QQuickWindow &, const QString &);
#endif

int main(int argc, char *argv[]) {
    QGuiApplication app(argc, argv);
    QCoreApplication::setOrganizationName("Tramavelo");
    QCoreApplication::setApplicationName("TramaveloDesktop");
    QGuiApplication::setWindowIcon(QIcon(":/qt/qml/Tramavelo/Desktop/logo.png"));
    QCommandLineParser parser;
    const QCommandLineOption safe("software", "Draw the Qt interface by software instead of using the normal graphics backend.");
    parser.addOption(safe);
#ifdef TRAMAVELO_ENABLE_SMOKE
    const QCommandLineOption verify("smoke-test", "Run a local desktop validation in an empty output folder.", "directory");
    parser.addOption(verify);
#endif
    parser.addHelpOption();
    parser.addPositionalArgument("project", "Optional local Tramavelo timeline JSON.");
    parser.process(app);
    const bool useSoftware = parser.isSet(safe) || qEnvironmentVariable("QT_QUICK_BACKEND") == "software";
    if (useSoftware) QQuickWindow::setGraphicsApi(QSGRendererInterface::Software);
    QQuickStyle::setStyle("Fusion");
    Workbench studio(useSoftware);
    Assistant assistant(studio);
    QTranslator translator, qtTranslator, controlsTranslator;
    QQmlApplicationEngine engine;
    auto translate = [&] {
        app.removeTranslator(&translator);
        app.removeTranslator(&qtTranslator);
        app.removeTranslator(&controlsTranslator);
        QLocale::setDefault(QLocale(studio.language()));
        if (studio.language() == "es") {
            if (qtTranslator.load("qtbase_es", QLibraryInfo::path(QLibraryInfo::TranslationsPath))) app.installTranslator(&qtTranslator);
            if (controlsTranslator.load("qtdeclarative_es", QLibraryInfo::path(QLibraryInfo::TranslationsPath))) app.installTranslator(&controlsTranslator);
            if (translator.load(":/i18n/tramavelo_es.qm")) app.installTranslator(&translator);
        }
        engine.retranslate();
    };
    translate();
    QObject::connect(&studio, &Workbench::languageChanged, &engine, translate);
    engine.setInitialProperties({{"studio", QVariant::fromValue(&studio)}, {"assistant", QVariant::fromValue(&assistant)}});
    engine.loadFromModule("Tramavelo.Desktop", "Main");
    if (engine.rootObjects().isEmpty()) return 1;
#ifdef TRAMAVELO_ENABLE_SMOKE
    if (parser.isSet(verify)) {
        auto *window = qobject_cast<QQuickWindow *>(engine.rootObjects().front());
        if (!window || !startSmoke(studio, *window, parser.value(verify))) return 2;
        return app.exec();
    }
#endif
    if (!parser.positionalArguments().isEmpty()) studio.openProject(QUrl::fromLocalFile(parser.positionalArguments().first()));
    return app.exec();
}
