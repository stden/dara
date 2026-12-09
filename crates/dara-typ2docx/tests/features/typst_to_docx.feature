Feature: Compile Typst to Word

  Scenario: Paragraph text is written into the document
    Given a Typst source:
      """
      Hello, world.
      """
    When I compile it to Word
    Then word/document.xml contains "Hello, world."

  Scenario: A heading uses a Word heading style
    Given a Typst source:
      """
      = Введение
      Пример заголовка.
      """
    When I compile it to Word
    Then word/document.xml contains "ВВЕДЕНИЕ"
    And word/document.xml contains "Heading1"

  Scenario: A table uses Word table markup
    Given a Typst source:
      """
      #table(columns: 2, [Item], [Count], [Pens], [2])
      """
    When I compile it to Word
    Then word/document.xml contains "<w:tbl"
    And word/document.xml contains "Item"
    And word/document.xml contains "Count"

  Scenario: A fraction uses editable Word math
    Given a Typst source:
      """
      $ v = d / t $
      """
    When I compile it to Word
    Then word/document.xml contains "<m:oMath>"
    And word/document.xml contains "<m:f>"

  Scenario: Document metadata reaches the core properties
    Given a Typst source:
      """
      #set document(title: "Example Report", author: "Alice Example")
      Sample text.
      """
    When I compile it to Word
    Then docProps/core.xml contains "Example Report"
    And docProps/core.xml contains "Alice Example"
