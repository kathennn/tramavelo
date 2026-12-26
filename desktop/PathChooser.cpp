#include "PathChooser.h"

#include <QDialog>
#include <QDir>
#include <QFileDialog>
#include <QHBoxLayout>
#include <QLabel>
#include <QLineEdit>
#include <QPushButton>
#include <QVBoxLayout>
#include <QWindow>

void PathChooser::open(int operation, QWindow *parent) {
    if (dialog_ || !parent || operation < 0 || operation > 3) return;
    const bool create = operation == 1;
    const bool exportVideo = operation == 2;
    const bool local = operation == 3;
    const auto title = local ? tr("Allow a local project session") : create ? tr("New from example…") : exportVideo ? tr("Export MP4") : tr("Open a project");
    const auto instruction = local ? tr("Choose an existing output folder outside the project folder. The local session can read the open project and create new MP4 files in the chosen folder. It cannot replace files.") : create ? tr("Enter the path to an empty local folder, or browse for it.")
        : exportVideo ? tr("Enter a new local .mp4 path, or browse to choose where to save it.")
        : tr("Enter the path to a local timeline .json file, or browse for it.");
    const auto confirmText = local ? tr("Allow this session") : create ? tr("Create project") : exportVideo ? tr("Export video") : tr("Open project");
    auto *dialog = new QDialog;
    dialog_ = dialog;
    dialog->setObjectName("pathOperationDialog");
    dialog->setWindowTitle(title);
    dialog->setAccessibleName(title);
    dialog->setAttribute(Qt::WA_DeleteOnClose);
    dialog->setWindowModality(Qt::ApplicationModal);
    dialog->setMinimumWidth(590);
    // Match the workbench while using a standard editable widget that supports the platform text APIs.
    dialog->setStyleSheet("QDialog { background: #152131; color: #f2f5fa; }"
        "QLabel { color: #f2f5fa; } QLineEdit, QPushButton { background: #192739; color: #f2f5fa;"
        " border: 1px solid #526784; border-radius: 5px; padding: 8px; }"
        "QLineEdit:focus, QPushButton:focus { border-color: #82dcc8; }"
        "QPushButton:disabled { color: #91a4bc; }"
        "QPushButton:default:enabled { background: #ffc66e; color: #0b131f; }"
        "QLabel#pathError { color: #ffa58a; }");
    auto *layout = new QVBoxLayout(dialog);
    layout->setContentsMargins(17, 17, 17, 17);
    layout->setSpacing(11);
    auto *help = new QLabel(instruction, dialog);
    help->setWordWrap(true);
    layout->addWidget(help);
    auto *label = new QLabel(tr("Local path"), dialog);
    layout->addWidget(label);
    auto *pathRow = new QHBoxLayout;
    auto *field = new QLineEdit(dialog);
    field->setObjectName("operationPathInput");
    field->setAccessibleName(label->text());
    field->setAccessibleDescription(instruction);
    label->setBuddy(field);
    pathRow->addWidget(field, 1);
    auto *browse = new QPushButton(tr("Browse…"), dialog);
    pathRow->addWidget(browse);
    layout->addLayout(pathRow);
    auto *error = new QLabel(tr("Enter an absolute path on this computer."), dialog);
    error->setObjectName("pathError");
    error->setWordWrap(true);
    error->hide();
    layout->addWidget(error);
    auto *actions = new QHBoxLayout;
    actions->addStretch();
    auto *cancel = new QPushButton(tr("Cancel"), dialog);
    auto *confirm = new QPushButton(confirmText, dialog);
    confirm->setDefault(true);
    confirm->setEnabled(false);
    actions->addWidget(cancel);
    actions->addWidget(confirm);
    layout->addLayout(actions);
    connect(field, &QLineEdit::textChanged, dialog, [error, confirm](const QString &text) {
        error->hide();
        confirm->setEnabled(!text.isEmpty());
    });
    connect(browse, &QPushButton::clicked, dialog, [=] {
        const auto picked = (create || local) ? QFileDialog::getExistingDirectory(dialog, title, field->text())
            : exportVideo ? QFileDialog::getSaveFileName(dialog, title, field->text(), tr("MP4 videos (*.mp4)"))
            : QFileDialog::getOpenFileName(dialog, title, field->text(), tr("Tramavelo timelines (*.json)"));
        if (!picked.isEmpty()) field->setText(QDir::toNativeSeparators(picked));
        field->setFocus();
    });
    connect(cancel, &QPushButton::clicked, dialog, &QDialog::reject);
    connect(confirm, &QPushButton::clicked, dialog, [this, dialog, field, error, operation] {
        const auto path = QDir::fromNativeSeparators(field->text());
        if (!QDir::isAbsolutePath(path) || path.startsWith("//") || path.startsWith(":") || path.contains(QChar::Null)) {
            error->show();
            field->setFocus();
            return;
        }
        dialog->accept();
        emit pathConfirmed(operation, QUrl::fromLocalFile(path));
    });
    dialog->winId();
    if (dialog->windowHandle()) dialog->windowHandle()->setTransientParent(parent);
    dialog->show();
    field->setFocus(Qt::TabFocusReason);
}
