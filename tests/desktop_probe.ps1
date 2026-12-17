$ErrorActionPreference = 'Stop'
if ($env:ORBIT_TEST_KIND -eq 'wpf') {
  Add-Type -AssemblyName PresentationFramework
  $w = [Windows.Markup.XamlReader]::Parse(@"
<Window xmlns="http://schemas.microsoft.com/winfx/2006/xaml/presentation" Width="440" Height="330" FontSize="20">
  <StackPanel Margin="16">
    <TextBlock Text="Invoice 482 ready"/>
    <TextBox AutomationProperties.Name="Reference" Text="Blue 915"/>
    <PasswordBox AutomationProperties.Name="Secret" Password="Hidden498"/>
    <Button Content="Review"/>
    <RichTextBox Height="85"><FlowDocument><Paragraph>Document total 843</Paragraph></FlowDocument></RichTextBox>
  </StackPanel>
</Window>
"@)
  $w.Title = $env:ORBIT_TEST_TITLE
  $w.Content.Children[3].Add_Click({$w.Content.Children[0].Text='Approved 642'})
  $w.Add_ContentRendered({$w.Activate() | Out-Null; $w.Content.Children[1].Focus() | Out-Null})
  $w.ShowDialog() | Out-Null
} else {
  Add-Type -AssemblyName System.Windows.Forms
  $w = [Windows.Forms.Form]::new()
  $w.Text = $env:ORBIT_TEST_TITLE
  $w.Width = 440
  $w.Height = 320
  $w.Font = [Drawing.Font]::new('Segoe UI',16)
  foreach ($type in 'Label','TextBox','TextBox','Button') {
    $c = New-Object "Windows.Forms.$type"
    $c.SetBounds(15,15+55*$w.Controls.Count,360,45)
    $w.Controls.Add($c)
  }
  $w.Controls[0].Text='Invoice 482 ready'
  $w.Controls[1].AccessibleName='Reference'
  $w.Controls[1].Text='Blue 915'
  $w.Controls[2].UseSystemPasswordChar=$true
  $w.Controls[2].Text='Hidden498'
  $w.Controls[3].Text='Review'
  $statusLabel = $w.Controls[0]
  $w.Controls[3].Add_Click({$statusLabel.Text='Approved 642'})
  $w.Add_Shown({$w.Activate(); $w.Controls[1].Focus() | Out-Null})
  [Windows.Forms.Application]::Run($w)
}
